use super::{
    BATCH, launch,
    model::{LaunchJob, Queue, QueueItem, State, VersionPlan},
};
use ql_core::{Instance, InstanceConfigJson, ListEntry};
use std::sync::Arc;
use tokio::sync::{Semaphore, mpsc, watch};

pub async fn prepare_all(
    plans: Vec<VersionPlan>,
    redownload: bool,
    queue: Option<Queue>,
    state: Arc<State>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let mut plans = plans.into_iter();
    let mut tasks = tokio::task::JoinSet::new();

    loop {
        if *stop_rx.borrow() {
            tasks.abort_all();
            break;
        }

        while tasks.len() < BATCH && !*stop_rx.borrow() {
            let Some(plan) = plans.next() else {
                break;
            };
            let queue = queue.clone();
            let state = state.clone();
            tasks.spawn(async move {
                if plan.name.is_empty() {
                    state.add_error(format!("{}: invalid instance name", plan.version_id));
                    if let Some(queue) = queue {
                        queue.finish();
                    }
                    return;
                }

                let instance = Instance::client(&plan.name);

                if !redownload && ql_instances::is_instance_downloaded(&instance).await {
                    println!("Using existing {}", plan.name);
                    reset_to_vanilla(&instance, &state).await;
                } else {
                    let path = instance.get_instance_path();
                    _ = tokio::fs::remove_dir_all(&path).await;

                    println!("- Downloading {}", plan.name);
                    if let Err(err) = ql_instances::create_instance(
                        plan.name.clone(),
                        ListEntry::new(plan.name.clone()),
                        None,
                        false,
                    )
                    .await
                    {
                        state.add_error(format!("{}: {err}", plan.name));
                        if let Some(queue) = queue {
                            queue.finish();
                        }
                        return;
                    }

                    println!("+ Downloaded {}", plan.name);
                }

                if let Some(queue) = queue {
                    queue.job(LaunchJob {
                        name: plan.name,
                        loader: None,
                        next: plan.loaders,
                    });
                }
            });
        }

        if tasks.is_empty() {
            break;
        }

        tokio::select! {
            _ = tasks.join_next() => {}
            res = stop_rx.changed() => {
                if res.is_err() || *stop_rx.borrow() {
                    tasks.abort_all();
                    break;
                }
            }
        }
    }
}

async fn reset_to_vanilla(instance: &Instance, state: &State) {
    let Ok(config) = InstanceConfigJson::read(instance).await else {
        return;
    };
    if config.mod_type.is_vanilla() {
        return;
    }

    if let Err(err) = ql_mod_manager::loaders::uninstall_loader(instance.clone()).await {
        state.add_error(format!(
            "{}: failed to reset to vanilla: {err}",
            instance.get_name()
        ));
    }
}

pub async fn launch_all(
    mut rx: mpsc::UnboundedReceiver<QueueItem>,
    queue: Queue,
    installs: Arc<Semaphore>,
    timeout: f32,
    verbose: bool,
    state: Arc<State>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let mut i = 1;
    loop {
        if *stop_rx.borrow() {
            break;
        }

        let item = tokio::select! {
            item = rx.recv() => match item {
                Some(item) => item,
                None => break,
            },
            res = stop_rx.changed() => {
                if res.is_err() || *stop_rx.borrow() {
                    break;
                }
                continue;
            }
        };

        let job = match item {
            QueueItem::Job(job) => job,
            QueueItem::Done => break,
        };

        if *stop_rx.borrow() {
            break;
        }

        let label = job.label();
        println!("Launching {label}");
        match launch::launch(&job.name, timeout, verbose).await {
            Ok(true) => println!("{label} succeeded ({i})"),
            Ok(false) => {
                println!("{label} failed ({i})");
                state.add_error(format!("{label}: no window found"));
            }
            Err(err) => {
                println!("{label} failed ({i})");
                state.add_error(format!("{label}: {err}"));
            }
        }
        i += 1;

        let Some((next_loader, next)) = job
            .next
            .split_first()
            .map(|(loader, rest)| (*loader, rest.to_vec()))
        else {
            queue.finish();
            continue;
        };

        // Uninstall the current loader and install the next one in the
        // background, while other versions continue to launch.
        let queue = queue.clone();
        let state = state.clone();
        let installs = installs.clone();
        let stop_rx = stop_rx.clone();
        let name = job.name;
        let current = job.loader;

        tokio::spawn(async move {
            if *stop_rx.borrow() {
                return;
            }
            let Ok(_permit) = installs.acquire().await else {
                queue.finish();
                return;
            };

            let instance = Instance::client(&name);

            if let Some(current) = current
                && let Err(err) = ql_mod_manager::loaders::uninstall_loader(instance.clone()).await
            {
                state.add_error(format!("{name} ({current}): uninstall failed: {err}"));
                queue.finish();
                return;
            }

            println!("- Installing {next_loader} for {}", instance.name);
            let result = ql_mod_manager::loaders::install_specified_loader(
                instance,
                next_loader.to_loader(),
                None,
                None,
            )
            .await;

            match result {
                Ok(ql_mod_manager::loaders::LoaderInstallResult::Ok) => {
                    queue.job(LaunchJob {
                        name,
                        loader: Some(next_loader),
                        next,
                    });
                }
                Ok(result) => {
                    state.add_error(format!(
                        "{name} ({next_loader}): unsupported loader install: {result:?}"
                    ));
                }
                Err(err) => {
                    state.add_error(format!("{name} ({next_loader}): install failed: {err}"));
                }
            }
        });
    }
}
