use iced::{
    Length,
    widget::{self, column, text},
};

use crate::{
    config::LauncherConfig,
    menu_renderer::{
        Element,
        onboarding::{IMG_MOD_DESCRIPTION, IMG_MOD_MANAGE, IMG_MOD_STORE},
        tsubtitle,
    },
    state::RpcMessage,
};

pub fn changelog(config: &LauncherConfig) -> Element<'static> {
    column![
        text("0.6.0").size(40),
        widget::container(
            column![
                text("Discord Rich Presence").size(20),
                widget::toggler(config.c_rpc_enabled())
                    .label("Enable Discord Rich Presence")
                    .on_toggle(|enabled| RpcMessage::Toggle(enabled).into()),
                text("Allow others to see your gameplay activity in Discord\nMore info below...")
                    .size(12)
                    .style(tsubtitle),
            ]
            .spacing(7),
        )
        .padding(12),
        section(
            "TLDR;",
            &[
                (0, "Redesigned Mod Store with category filters, improved descriptions and image galleries."),
                (0, "Added customizable Discord Rich Presence."),
                (0, "Improved Mod Management with dependency controls, quick uninstalling and more."),
                (0, "Resource packs and shaders are now integrated into the Mods screen."),
                (0, "Major UX and performance improvements, alongside numerous bug fixes."),
            ],
            None,
        ),
        text("Thank you for your patience! It took 10 months to make this release, compared to our usual 3 month schedule. This was caused by burnout, personal problems, and me being really busy with life.")
            .size(14),
        text("I don't expect my availability to improve significantly until around April 2027, so future releases may continue to take longer than usual.")
            .size(14),
        text("Oh, and (belated) Merry Christmas and a Happy New Year!"),
        divider(),
        section(
            "Discord Rich Presence",
            &[
                (0, "Added support for displaying your status in Discord through Rich Presence"),
                (0, "Fully customizable: you can display any text or data"),
                (1, "(such as game version or instance name)"),
            ],
            None,
        ),
        divider(),
        text("Mods").size(32),
        section(
            "Mod Store",
            &[
                (0, "Redesigned, now with a new look and many features"),
                (0, "Added category filters:"),
                (1, "Filter mods, resource packs and shaders by various search categories!"),
            ],
            Some(IMG_MOD_STORE.clone()),
        ),
        section(
            "Mod Descriptions",
            &[
                (0, "Now with cleaner UI, links and gallery viewer"),
                (1, "Mods menu: Right click -> Mod Details now takes you directly to description page"),
            ],
            Some(IMG_MOD_DESCRIPTION.clone()),
        ),
        section(
            "Recommended Mods",
            &[
                (0, "Improved menu design with two columns, filters and increased information density"),
                (0, "Added more curated mods (thanks @Void98)"),
            ],
            None,
        ),
        section(
            "Other",
            &[
                (0, "Resource packs and shaders can now be managed from the Mods screen, and are visible in the list"),
                (0, "Improved control over dependencies now with deletion/toggling"),
                (1, "Also you can now hover over a dependency mod to see what depends on it!"),
                (0, "Added \"Copy ID\" context menu option in Mods list"),
                (0, "Added a button to open the mods, resource packs or shader folder"),
            ],
            Some(IMG_MOD_MANAGE.clone()),
        ),
        divider(),
        section(
            "Features",
            &[
                (0, "Environment variables can now be set in instance settings (thanks @SreehariAnil)"),
                (0, "Automatic changelog generation after updating mods, showing version changes (thanks @Void98)"),
                (0, "Added success notification messages for common tasks (eg: installing/uninstalling mod loaders, importing/exporting presets)"),

                (0, "New global launcher behavior on game launch:"),
                (1, "Option to minimize (new), close, or do nothing after launching a game"),
                (1, "Moved from per-instance settings to global launcher settings"),

                (0, "Added --prelaunch-prefix YOURPREFIX CLI argument for launching game from CLI"),
                (1, "Wraps the java command in YOURPREFIX command (eg: prime-run, gamemoderun, mangohud)"),
                (1, "Already in UI, just exposed in CLI now"),

                (0, "Added dynamic memory limits when allocating RAM to instances"),
                (0, "Added first-class Nix support, including NixOS and Home Manager modules"),
                (0, "Added launcher cache and asset cleanup controls (via UI, CLI commands, and a new weekly automatic cleanup task)"),
                (0, "Launcher libraries are now shared across instances, with unused libraries cleaned up automatically"),
                (1, "May save gigabytes of space if you're a heavy QL user"),
            ],
            None,
        ),
        section(
            "UI/UX",
            &[
                (0, "Restyled many UI elements with a skeumorphic look; gradients, glow and all"),
                (1, "Please do give feedback! We want to know your thoughts"),
                (0, "Improved design of Launcher Settings and moved many options to new \"Launcher\" page"),
                (0, "Servers and clients are now unified in one list"),
                (1, "Note: the server manager is still experimental, enable with `--enable-server-manager`"),
                (0, "The instances list now updates in real time if your instances change on disk"),
            ],
            None,
        ),
        section(
            "Technical",
            &[
                (-1, "macOS"),
                (0, "Now uses my fork of lwjgl2 based on legacyfabric's fork: https://github.com/Mrmayman/lwjgl/"),
                (0, "Fixed a GLFW window icon error that caused crashes on versions 1.13–1.18 (fixed using a Java agent)."),
                (0, "Crashes on many versions, both old and new, should now be fixed."),
                (-1, "Caching"),
                (0, "Network requests use HTTP caching, with controls to clear or disable the cache."),
            ],
            None,
        ),
        divider(),
        section(
            "Security",
            &[
                (0, "Fixed a path traversal vulnerability in the experimental instance import feature (`--enable-mmc-import`) where a maliciously crafted zip file could write files outside the QuantumLauncher directory during import. Thanks to Younghun Lee (@gnsehfvlr: https://github.com/gnsehfvlr) for reporting this responsibly."),
                (0, "A similar path traversal vulnerability in malicious modrinth modpacks was also fixed. Thanks to [@zerovexz](https://github.com/zerovexz) for reporting this responsibly."),
                (0, "This same fix was applied to many other areas of the launcher."),
            ],
            None,
        ),
        divider(),
        section(
            "Fixes",
            &[
                (0, "Fixed \"system theme\" error spam on Raspberry Pi OS, LXDE, Openbox, etc"),
                (0, "Fixed launcher auto-updater not supporting .tar.gz files (only .zip)"),
                (0, "Fixed Java binary detection and handling across alternate platforms (including Linux ARM) and versions"),
                (0, "Fixed Java download issues caused by caching"),
                (0, "Fixed switching to server manager messing up folder organization"),
                (0, "Fixed the Logs tab not updating when switching instances or showing output from another instance"),
                (0, "Fixed up/down arrow key instance selection following creation date order rather than the order shown in sidebar"),
                (0, "Reduced clashing between sidebar resizing and scrollbar in main menu"),
                (0, "Fixed the launch button remaining stuck on “Launching…” if account refresh fails"),
                (0, "Fixed 1.13-1.20.1 crashing when running in native Linux Wayland (instead of XWayland)"),
                (0, "Fixed game log having broken newlines"),
                (0, "Fixed game argument parsing breaking when standalone flags (such as `--demo` or custom flags) are present on Forge 1.7.10–1.12.2 and OptiFine"),
                (0, "Windows users now get Azul Zulu Java instead of Mojang-provided Java, fixing many issues (eg: Forge installer failure)"),

                (-1, "Mods"),
                (0, "Fixed major performance issues and memory usage in Mods screen and Mod Store when browsing large mod lists"),
                (1, "Root cause: excessively high-resolution mod icons (up to 1080p/4K)"),
                (1, "Icons are now downscaled to 40×40"),
                (0, "Fixed Minecraft 26.x version handling and NeoForge version matching (26.1 and above)"),
                (0, "Fixed fabric installation failure on very old versions (eg. classic)"),
                (0, "Fixed Modrinth pages sometimes appearing after selecting Curseforge, and vice versa"),
                (0, "Fixed mods installed through Curseforge modpacks internally being stored as Modrinth mods"),
                (0, "Fixed crashes in certain 26.2 pre-releases and 26.1 snapshots (now bypasses BetterJSONs, uses Mojang manifests)"),
                (0, "Improved handling of new Minecraft snapshots and Fabric download edge cases"),
                (0, "Fixed garbled version numbers in the mod updater"),
                (0, "Fixed Quilt not being properly installed for modern versions (reinstall Quilt for the update)"),
                (0, "Fixed bold/italic text in mod descriptions unpredictably using random OS fonts instead of the default Inter font"),
                (0, "Fixed Fabric API occasionally duplicating or being missed when installing Fabric modpacks"),
                (0, "Improved Quilt (Fabric mod) and NeoForge 1.20.1 (Forge mod) compatibility across Modrinth and CurseForge"),
                (0, "Fixed Mod Store pagination and search error handling on Modrinth and CurseForge"),
                (0, "Improved cross-backend dependency tracking between Modrinth and CurseForge mods"),
                (0, "Fixed Quilt version list sorting patch and pre-release versions out of order"),
                (0, "Fixed Forge classpath migration failing on newer relative paths or Windows instances"),

                (-1, "Forge"),
                (0, "Fixed freeze when uninstalling Optifine in an Optifine + Forge setup"),
                (0, "Sped up Forge installation and fixed flaky `SocketTimeoutException` failures by reusing the already-downloaded Minecraft JAR and retrying transient network errors"),
                (0, "Fixed Forge installation failing on certain versions due to library classifiers/extensions, 0-byte cached files, or Java version mismatches"),
                (0, "Fixed Forge leaving behind temporary installer files after installation"),
                (0, "Fixed pre-1.12 Forge server installations downloading the wrong installer JAR"),
                (0, "Fixed Forge uninstallation leaving stale loader metadata behind or overwriting restored OptiFine config"),

                (-1, "CurseForge"),
                (0, "Fixed mods installed through CurseForge modpacks internally being stored as Modrinth mods"),
                (0, "Fixed CurseForge modpacks (such as RLCraft 2.9.3) picking outdated versions when the latest release wasn't tagged with a mod loader"),
                (0, "Significantly sped up CurseForge modpack installation by batching file lookups"),
                (0, "Fixed CurseForge mods installing optional or incompatible dependencies instead of only required ones"),
                (0, "Fixed CurseForge modpack install progress and mod indexing when files are already on disk or require manual download"),
                (0, "Fixed CurseForge Mod Store search not properly detecting the end of results"),

                (-1, "Modrinth"),
                (0, "Fixed Modrinth .mrpack modpacks not adding installed mods to the Mods list, failing on Vanilla packs, or failing to parse packs that omit optional env metadata"),
                (0, "Fixed Modrinth modpacks not falling back to mirror download URLs or skipping already-downloaded files"),
                (0, "Fixed incompatible Modrinth mods silently succeeding without installing required dependencies"),
            ],
            None,
        ),
        widget::horizontal_rule(1),
        text("Ready to experience your new launcher now? Hit continue!").size(20),
    ]
    .padding(10)
    .spacing(12)
    .into()
}

fn section(
    title: &'static str,
    items: &'static [(i8, &'static str)],
    image: Option<widget::image::Handle>,
) -> Element<'static> {
    let rows = items.iter().map(|(level, item)| -> Element<'static> {
        if *level < 0 {
            text(*item).size(20).into()
        } else {
            widget::row![
                widget::Space::with_width(Length::Fixed(f32::from(*level) * 18.0)),
                text(format!("• {item}")).size(if *level == 0 { 14 } else { 13 }),
            ]
            .width(Length::Fill)
            .into()
        }
    });

    widget::container(
        column![text(title).size(26), column(rows).spacing(5)]
            .push_maybe(image.map(screenshot))
            .spacing(10),
    )
    .padding(12)
    .into()
}

fn divider() -> Element<'static> {
    widget::horizontal_rule(1).into()
}

fn screenshot(handle: widget::image::Handle) -> Element<'static> {
    widget::image(handle)
        .width(Length::Fill)
        .height(Length::Fixed(360.0))
        .content_fit(iced::ContentFit::ScaleDown)
        .into()
}
