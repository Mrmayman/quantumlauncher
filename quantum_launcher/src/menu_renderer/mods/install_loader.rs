use iced::{
    Alignment, Length,
    widget::{self, column, row},
};
use ql_core::Instance;
use ql_mod_manager::loaders::fabric::{self, FabricVersionList};

use crate::state::{InstallPaperMessage, MenuInstallPaper};
use crate::stylesheet::color::Color;
use crate::{
    icons,
    menu_renderer::{Element, back_button, button_with_icon, fabric::version_picker},
    state::{
        InstallFabricMessage, InstallOptifineMessage, ManageModsMessage, MenuInstallFabric,
        MenuInstallForge, MenuInstallOptifine, Message,
    },
    stylesheet::styles::LauncherTheme,
};

impl MenuInstallOptifine {
    pub fn view(&'_ self) -> Element<'_> {
        match self {
            MenuInstallOptifine::InstallingB173 => {
                column![widget::text("Installing OptiFine for Beta 1.7.3...").size(20)].padding(10)
            }
            MenuInstallOptifine::Installing {
                optifine_install_progress,
                java_install_progress,
                is_java_being_installed,
                ..
            } => column![
                widget::text("Installing OptiFine").size(20),
                optifine_install_progress.view()
            ]
            .push_maybe(
                java_install_progress
                    .as_ref()
                    .filter(|_| *is_java_being_installed)
                    .map(|java| java.view()),
            )
            .padding(10)
            .spacing(10),
            MenuInstallOptifine::Choosing {
                delete_installer,
                drag_and_drop_hovered,
                version,
                ..
            } => {
                let menu = self
                    .install_optifine_screen(version, *delete_installer)
                    .padding(10)
                    .spacing(10);
                if *drag_and_drop_hovered {
                    column![widget::stack!(
                        menu,
                        widget::center(widget::button(
                            widget::text("Drag and drop the OptiFine installer").size(20)
                        ))
                    )]
                } else {
                    menu
                }
            }
        }
        .into()
    }

    fn install_optifine_screen<'a>(
        &self,
        version: &str,
        delete_installer: bool,
    ) -> widget::Column<'a, Message, LauncherTheme, iced::Renderer> {
        column![
            row![
                back_button().on_press(ManageModsMessage::Open.into()),
                widget::text!("Install OptiFine ({version})").size(20),
            ].spacing(10).align_y(Alignment::Center),
            widget::container(
                column![
                    "1. Open the OptiFine download page and download the installer.",
                    "WARNING: Make sure to download the correct version. You may need to click 'Show all versions'",
                    widget::button("Open download page")
                        .on_press(Message::CoreOpenLink(self.get_url().to_owned()))
                ]
                .padding(10)
                .spacing(10)
            ),
            widget::container(
                column![
                    "2. Select the installer file",
                    widget::checkbox("Delete installer after use", delete_installer)
                        .size(14)
                        .text_size(14)
                        .style(|t: &LauncherTheme, s| t.style_checkbox(s, Some(Color::SecondLight)))
                        .on_toggle(|t| InstallOptifineMessage::DeleteInstallerToggle(t).into()),
                    widget::button("Select File")
                        .on_press(InstallOptifineMessage::SelectInstallerStart.into())
                ]
                .padding(10)
                .spacing(10)
            )
        ]
        .width(Length::Fill)
        .height(Length::Fill)
    }
}

impl MenuInstallFabric {
    pub fn view(&'_ self, selected_instance: &Instance, tick_timer: usize) -> Element<'_> {
        match self {
            MenuInstallFabric::Loading { is_quilt, .. } => {
                let loader_name = if *is_quilt { "Quilt" } else { "Fabric" };
                let dots = ".".repeat((tick_timer % 3) + 1);

                column![
                    back_button().on_press(ManageModsMessage::Open.into()),
                    widget::text!("Loading {loader_name} version list{dots}").size(20)
                ]
            }
            MenuInstallFabric::Loaded {
                progress: Some(progress),
                backend,
                ..
            }
            | MenuInstallFabric::Installing { backend, progress } => {
                column![
                    widget::text!("Installing {backend}...").size(20),
                    progress.view(),
                ]
            }
            MenuInstallFabric::Unsupported(is_quilt) => {
                column![
                    back_button().on_press(ManageModsMessage::Open.into()),
                    widget::text!(
                        "{} is unsupported for this Minecraft version.",
                        if *is_quilt { "Quilt" } else { "Fabric" }
                    )
                ]
            }
            MenuInstallFabric::Loaded {
                fabric_versions: FabricVersionList::Unsupported,
                backend,
                ..
            } => {
                column![
                    back_button().on_press(ManageModsMessage::Open.into()),
                    widget::text!("{backend} is unsupported for this Minecraft version.")
                ]
            }
            MenuInstallFabric::Loaded {
                backend,
                fabric_version,
                fabric_versions,
                ..
            } => install_fabric_main(selected_instance, backend, fabric_version, fabric_versions),
        }
        .padding(10)
        .spacing(10)
        .into()
    }
}

fn install_fabric_main<'a>(
    selected_instance: &Instance,
    backend: &'a fabric::BackendType,
    selected_fabric_version: &'a str,
    fabric_versions: &'a FabricVersionList,
) -> widget::Column<'a, Message, LauncherTheme> {
    let picker = version_picker(
        fabric_versions,
        *backend,
        Some(selected_fabric_version),
        Some("Version:"),
        |b| InstallFabricMessage::ChangeBackend(b).into(),
        |n| InstallFabricMessage::VersionSelected(n.loader.version).into(),
    );

    column![
        back_button().on_press(ManageModsMessage::Open.into()),
        widget::text!("Install {backend} for \"{}\"", selected_instance.get_name()).size(20),
        picker,
        button_with_icon(icons::download(), "Install", 16)
            .on_press(InstallFabricMessage::ButtonClicked.into()),
    ]
}

impl MenuInstallForge {
    pub fn view(&'_ self) -> Element<'_> {
        let main_block = column![
            widget::text("Installing Forge/NeoForge...").size(20),
            self.forge_progress.view()
        ]
        .spacing(10);

        if self.is_java_getting_installed && self.java_progress.num < 1.0 {
            column![
                main_block,
                widget::text("Installing Java...").size(20),
                self.java_progress.view()
            ]
        } else {
            main_block
        }
        .padding(20)
        .spacing(10)
        .into()
    }
}

impl MenuInstallPaper {
    pub fn view(&'_ self, tick_timer: usize) -> Element<'_> {
        let dots = ".".repeat((tick_timer % 3) + 1);
        match self {
            MenuInstallPaper::Loading { .. } => column![
                back_button().on_press(ManageModsMessage::Open.into()),
                widget::text!("Loading{dots}").size(20),
            ]
            .padding(10)
            .spacing(10)
            .into(),
            MenuInstallPaper::Loaded { version, versions } => column![
                back_button().on_press(ManageModsMessage::Open.into()),
                widget::text!("Select Version").size(20),
                row![widget::pick_list(versions.clone(), Some(version), |v| {
                    Message::InstallPaper(InstallPaperMessage::VersionSelected(v))
                })]
                .push_maybe(
                    versions
                        .first()
                        .is_some_and(|n| n == version)
                        .then_some("(latest, recommended)"),
                )
                .align_y(Alignment::Center),
                button_with_icon(icons::download(), "Install", 16)
                    .on_press(Message::InstallPaper(InstallPaperMessage::ButtonClicked)),
            ]
            .padding(10)
            .spacing(10)
            .into(),
            MenuInstallPaper::Installing => {
                column![widget::text!("Installing Paper{dots}").size(20)]
                    .padding(10)
                    .into()
            }
        }
    }
}
