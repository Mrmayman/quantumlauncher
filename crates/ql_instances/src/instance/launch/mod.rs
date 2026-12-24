use error::GameLaunchError;
use owo_colors::OwoColorize;
use ql_auth::AccountData;
use ql_core::{
    GenericProgress, Instance, LaunchedProcess, err, flags::redact_sensitive_info, info,
};
use std::sync::{Arc, mpsc::Sender};
use tokio::sync::Mutex;

pub(super) mod error;
#[cfg(not(target_os = "windows"))]
mod glfw_fix;
mod launcher;
pub use launcher::GameLauncher;
use ql_core::json::GlobalSettings;

/// Launches a Minecraft instance.
///
/// # Arguments
/// - `instance_name`: The name of the instance to launch.
/// - `username`: Username to use in-game.
///
/// Optional:
/// - `java_install_progress_sender`: Sends progress updates if Java is being installed.
///   To track progress, connect a progress bar receiver and poll it frequently.
/// - `library_progress_sender`: Sends progress updates when a missing library
///   has to be redownloaded before launching.
/// - `auth`: Account authentication data. Pass `None` for offline play.
/// - `global_settings`: Global launcher-level settings that apply to instance
///   like window width/height, etc.
/// - `extra_java_args`
pub async fn launch(
    instance_name: Arc<str>,
    username: String,
    java_install_progress_sender: Option<Sender<GenericProgress>>,
    library_progress_sender: Option<Sender<GenericProgress>>,
    auth: Option<AccountData>,
    global_settings: Option<GlobalSettings>,
    extra_java_args: Vec<String>,
) -> Result<LaunchedProcess, GameLaunchError> {
    if username.is_empty() {
        return Err(GameLaunchError::UsernameIsEmpty);
    }
    if username.contains(' ') {
        return Err(GameLaunchError::UsernameHasSpaces);
    }

    let mut game_launcher = GameLauncher::new(
        instance_name.clone(),
        username,
        java_install_progress_sender,
        library_progress_sender,
        global_settings,
        extra_java_args,
    )
    .await?;

    game_launcher.migrate_old_instances().await?;
    game_launcher.create_mods_dir().await?;

    let mut game_arguments = game_launcher.init_game_arguments(auth.as_ref())?;
    let mut java_arguments = game_launcher.init_java_arguments(auth.as_ref()).await?;

    let fabric_json = game_launcher
        .setup_fabric(&mut java_arguments, &mut game_arguments)
        .await?;
    let forge_json = game_launcher
        .setup_forge(&mut java_arguments, &mut game_arguments)
        .await?;
    let optifine_json = game_launcher.setup_optifine(&mut game_arguments).await?;

    game_launcher.fill_java_arguments(&mut java_arguments);

    game_launcher
        .fill_game_arguments(&mut game_arguments, auth.as_ref())
        .await?;

    game_launcher.setup_logging(&mut java_arguments)?;
    let main_class = game_launcher.get_main_class(
        fabric_json.as_ref(),
        forge_json.as_ref(),
        optifine_json.as_ref(),
    );

    java_arguments.push("-cp".to_owned());
    java_arguments.push(
        game_launcher
            .get_class_path(
                fabric_json.as_ref(),
                forge_json.as_ref(),
                optifine_json.as_ref(),
                &main_class,
            )
            .await?,
    );
    java_arguments.push(main_class);

    info!(
        "Java args: {}\n",
        java_arguments.join(" ").to_string().bright_black()
    );

    print_censored_args(auth.as_ref(), &mut game_arguments);

    let (mut command, path) = game_launcher
        .get_command(game_arguments, java_arguments)
        .await?;
    let child = command
        .spawn()
        .map_err(|err| GameLaunchError::CommandError(err, path))?;
    if let Some(id) = child.id() {
        info!("Launched! PID: {id}");
    } else {
        err!("No ID found!");
    }

    Ok(LaunchedProcess {
        child: Arc::new(Mutex::new(child)),
        instance: Instance::client(&instance_name),
        is_classic_server: false,
    })
}

fn print_censored_args(auth: Option<&AccountData>, game_arguments: &mut Vec<String>) {
    if !redact_sensitive_info() {
        info!(
            "Game args: {}\n",
            game_arguments.join(" ").to_string().bright_black()
        );
        return;
    }

    censor(game_arguments, "--clientId", |args| {
        censor(args, "--session", |args| {
            censor(args, "--accessToken", |args| {
                censor(args, "--uuid", |args| {
                    censor_string(
                        args,
                        &auth
                            .as_ref()
                            .and_then(|n| n.access_token.clone())
                            .unwrap_or_default(),
                        |args| {
                            info!("Game args: {}\n", args.join(" ").to_string().bright_black());
                        },
                    );
                });
            });
        });
    });
}

fn censor<F: FnOnce(&mut Vec<String>)>(vec: &mut Vec<String>, argument: &str, code: F) {
    if let Some(index) = vec
        .iter_mut()
        .enumerate()
        .find_map(|(i, n)| (n == argument).then_some(i))
    {
        let old_id = vec.get(index + 1).cloned();
        if let Some(n) = vec.get_mut(index + 1) {
            "[REDACTED]".clone_into(n);
        }

        code(vec);

        if let Some(n) = vec.get_mut(index + 1)
            && let Some(old_id) = old_id
        {
            *n = old_id;
        }
    } else {
        code(vec);
    }
}

fn censor_string<F: FnOnce(&mut Vec<String>)>(vec: &[String], argument: &str, code: F) {
    let mut new = vec.to_owned();
    for s in &mut new {
        if s == argument {
            "[REDACTED]".clone_into(s);
        }
    }

    code(&mut new);
}

fn replace_var(string: &mut String, var: &str, value: &str) {
    *string = string.replace(&format!("${{{var}}}"), value);
}
