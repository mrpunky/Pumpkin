use pumpkin_data::world::{MSG_COMMAND_INCOMING, MSG_COMMAND_OUTGOING};
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, argument, command};
use crate::command::argument_types::client_parsed::MessageArgumentType;
use crate::command::argument_types::core::string::StringArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::node::Redirection;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::entity::EntityBase;

const NAMES: [&str; 3] = ["msg", "tell", "w"];
const DESCRIPTION: &str = "Sends a private message to one or more players.";
const PERMISSION: &str = "minecraft:command.msg";

struct MsgExecutor;

impl CommandExecutor for MsgExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_players(context, "targets")?;
        let msg = StringArgumentType::get(context, "message")?;

        let sender_name = &context.source.display_name;
        let msg_text = TextComponent::text(msg.to_string());

        if let Some(player) = context.source.player_or_none() {
            for target in &targets {
                player.send_message(
                    &msg_text,
                    MSG_COMMAND_OUTGOING,
                    &player.get_display_name(),
                    Some(&target.get_display_name()),
                );
                target.send_message(
                    &msg_text,
                    MSG_COMMAND_INCOMING,
                    &player.get_display_name(),
                    Some(&target.get_display_name()),
                );
            }
        } else {
            for target in &targets {
                if context.source.output.is_console() && !context.source.silent {
                    let outgoing = TextComponent::translate(
                        pumpkin_data::translation::java::COMMANDS_MESSAGE_DISPLAY_OUTGOING,
                        [target.get_display_name(), msg_text.clone()],
                    );
                    tracing::info!("{}", outgoing.get_text());
                }
                target.send_message(
                    &msg_text,
                    MSG_COMMAND_INCOMING,
                    sender_name,
                    Some(&target.get_display_name()),
                );
            }
        }

        Ok(targets.len() as i32)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Zero),
    ));

    let [main, aliases @ ..] = NAMES;
    let msg = dispatcher.register(
        command(main, DESCRIPTION).requires(PERMISSION).then(
            argument("targets", EntityArgumentType::Players)
                .then(argument("message", MessageArgumentType).executes(MsgExecutor)),
        ),
    );
    // `tell` and `w` redirect to `msg`, as in vanilla's `MsgCommand`.
    for alias in aliases {
        dispatcher.register(
            command(alias, DESCRIPTION)
                .requires(PERMISSION)
                .redirect(Redirection::Local(msg.into())),
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::{command::CommandSender, data::VanillaData, server::Server};
    use pumpkin_config::{AdvancedConfiguration, BasicConfiguration, TelemetryConfig};
    use pumpkin_util::{GameMode, math::vector3::Vector3};

    #[tokio::test(flavor = "multi_thread")]
    async fn logs_console_announcements_and_outgoing_whispers()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let basic = BasicConfiguration {
            default_level_name: dir.path().join("world").to_string_lossy().into_owned(),
            allow_nether: false,
            allow_end: false,
            ..Default::default()
        };
        let mut advanced = AdvancedConfiguration::default();
        advanced.networking.bedrock.online_mode = false;
        advanced.networking.bedrock.authentication.enabled = false;
        let server = Server::new(
            basic,
            advanced,
            TelemetryConfig {
                enabled: false,
                ..Default::default()
            },
            VanillaData::default(),
            vec![],
        )
        .await?;
        let world = server.worlds.load().first().cloned().ok_or("No world")?;
        let bot = server
            .spawn_simulated_player(
                &world,
                "Alice",
                Vector3::new(0.5, 70.0, 0.5),
                GameMode::Survival,
            )
            .await?;
        let console = CommandSender::Console.into_source(&server);
        let player = CommandSender::Player(bot.player().clone()).into_source(&server);
        let path = dir.path().join("commands.log");
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(std::fs::File::create(&path)?))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let dispatcher = server.command_dispatcher.load();
            dispatcher.handle_command(&console, "say hello_from_console");
            dispatcher.handle_command(&console, "msg Alice whisper_from_console");
            dispatcher.handle_command(&player, "msg Alice private_whisper");
        });
        let log = std::fs::read_to_string(path)?;
        assert_eq!(log.matches("[Server] hello_from_console").count(), 1);
        assert_eq!(
            log.matches("You whisper to Alice: whisper_from_console")
                .count(),
            1
        );
        assert!(!log.contains("private_whisper"));
        Ok(())
    }
}
