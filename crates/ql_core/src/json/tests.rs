use crate::json::version::normalize_game_id;

#[test]
fn test_normalize_game_id() {
    assert_eq!(normalize_game_id("1.21.1"), "1.21.1");
    assert_eq!(normalize_game_id("1.21.1-pre1"), "1.21.1-pre1");
    assert_eq!(normalize_game_id("26.1-pre1"), "26.1-pre-1");
}

#[cfg(test)]
mod library_tests {
    use crate::{
        OS_NAME,
        json::version::{Arch, Library},
    };

    fn parse(json: &str) -> Library {
        serde_json::from_str(json).expect("valid library json")
    }

    #[test]
    fn library_path_traversal_rejected() {
        let lib = parse(
            r#"{"name":"x","downloads":{"artifact":{"path":"../../evil.jar","sha1":"","size":1,"url":"https://example.com/x.jar"}}}"#,
        );
        assert!(!lib.is_path_safe());

        let lib = parse(r#"{"name":"..:..:..","url":"https://example.com/"}"#);
        assert!(!lib.is_path_safe());

        let lib = parse(r#"{"name":"foo","url":"https://example.com/"}"#);
        assert!(!lib.is_path_safe());
    }

    #[test]
    fn arch_from_name() {
        assert_eq!(Arch::from_name("natives-linux-arm64"), Some(Arch::Arm64));
        assert_eq!(Arch::from_name("natives-linux-aarch_64"), Some(Arch::Arm64));
        assert_eq!(Arch::from_name("natives-linux-arm32"), Some(Arch::Arm32));
        assert_eq!(Arch::from_name("natives-windows-x86"), Some(Arch::X86));
        assert_eq!(
            Arch::from_name("natives-windows-x86_64"),
            Some(Arch::X86_64)
        );
        assert_eq!(Arch::from_name("natives-linux"), None);
    }

    #[test]
    fn arch_matches_name() {
        assert!(Arch::X86_64.matches_name("org.lwjgl:lwjgl:3.3.3:natives-linux"));
        assert!(!Arch::Arm64.matches_name("org.lwjgl:lwjgl:3.3.3:natives-linux"));
        assert!(Arch::Arm64.matches_name("org.lwjgl:lwjgl:3.3.3:natives-linux-arm64"));
        assert!(!Arch::X86_64.matches_name("org.lwjgl:lwjgl:3.3.3:natives-windows-x86"));
        assert!(Arch::X86.matches_name("org.lwjgl:lwjgl:3.3.3:natives-windows-x86"));
        // Architecture-independent libraries are allowed everywhere.
        assert!(
            Arch::Arm64.matches_name("io.netty:netty-transport-native-unix-common:4.2.7.Final")
        );
    }

    #[test]
    fn mojang_lwjgl3_natives() {
        // Mojang omits `os.arch`; the architecture is encoded in the name.
        let generic = parse(&format!(
            r#"{{"name":"org.lwjgl:lwjgl:3.3.3:natives-linux","rules":[{{"action":"allow","os":{{"name":"{OS_NAME}"}}}}],"downloads":{{"artifact":{{"path":"x","sha1":"","size":1,"url":"https://example.com/x.jar"}}}}}}"#
        ));
        let arm = parse(&format!(
            r#"{{"name":"org.lwjgl:lwjgl:3.3.3:natives-linux-arm64","rules":[{{"action":"allow","os":{{"name":"{OS_NAME}"}}}}],"downloads":{{"artifact":{{"path":"x","sha1":"","size":1,"url":"https://example.com/x.jar"}}}}}}"#
        ));

        match Arch::current() {
            Arch::X86_64 => {
                assert!(generic.is_allowed());
                assert!(!arm.is_allowed());
            }
            Arch::Arm64 => {
                assert!(!generic.is_allowed());
                assert!(arm.is_allowed());
            }
            _ => {}
        }
    }

    #[test]
    fn betterjsons_lwjgl3_natives() {
        let generic = parse(&format!(
            r#"{{"name":"org.lwjgl:lwjgl:3.3.3:natives-linux","rules":[{{"action":"allow","os":{{"name":"{OS_NAME}"}}}}],"downloads":{{"artifact":{{"path":"x","sha1":"","size":1,"url":"https://example.com/x.jar"}}}}}}"#
        ));
        let arm = parse(&format!(
            r#"{{"name":"org.lwjgl:lwjgl:3.3.3:natives-linux-arm64","rules":[{{"action":"allow","os":{{"name":"{OS_NAME}","arch":"aarch64"}}}}],"downloads":{{"artifact":{{"path":"x","sha1":"","size":1,"url":"https://example.com/x.jar"}}}}}}"#
        ));

        match Arch::current() {
            Arch::X86_64 => {
                assert!(generic.is_allowed());
                assert!(!arm.is_allowed());
            }
            Arch::Arm64 => {
                assert!(!generic.is_allowed());
                assert!(arm.is_allowed());
            }
            _ => {}
        }
    }

    /// Regression test: rewriting a generic `natives-linux` LWJGL jar to the
    /// Linux ARM build must also rewrite the on-disk artifact path.
    /// Otherwise the ARM jar is stored at (and, if an x86_64 jar is already
    /// there, shadowed by) the x86_64 path in the shared libraries folder,
    /// so the wrong-arch natives get extracted and the game crashes.
    #[cfg(any(
        feature = "simulate_linux_arm64",
        all(target_os = "linux", target_arch = "aarch64")
    ))]
    #[test]
    fn linux_arm_natives_rewrite_artifact_path() {
        use crate::json::VersionDetails;

        let mut details: VersionDetails = serde_json::from_str(
            r#"{
                "assetIndex": {"id": "29", "sha1": "", "size": 1, "totalSize": 1, "url": "https://example.com/index.json"},
                "assets": "29",
                "downloads": {"client": {"sha1": "", "size": 1, "url": "https://example.com/client.jar"}},
                "id": "26.3",
                "libraries": [{
                    "name": "org.lwjgl:lwjgl:3.4.3:natives-linux",
                    "rules": [{"action": "allow", "os": {"name": "linux"}}],
                    "downloads": {"artifact": {
                        "path": "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar",
                        "sha1": "0123456789abcdef0123456789abcdef01234567",
                        "size": 12345,
                        "url": "https://libraries.minecraft.net/org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar"
                    }}
                }],
                "mainClass": "net.minecraft.client.main.Main",
                "releaseTime": "2026-12-24T00:00:00+00:00",
                "time": "2026-12-24T00:00:00+00:00",
                "type": "release"
            }"#,
        )
        .expect("valid version json");

        details.fix();

        let library = &details.libraries[0];
        assert_eq!(
            library.name.as_deref(),
            Some("org.lwjgl:lwjgl:3.4.3:natives-linux-arm64")
        );
        let artifact = library
            .get_artifact()
            .expect("library should have an artifact");
        assert!(
            artifact.url.ends_with("lwjgl-natives-linux-arm64.jar"),
            "unexpected url: {}",
            artifact.url
        );
        assert_eq!(
            artifact.get_path(),
            "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux-arm64.jar"
        );
    }

    /// Instances saved by a build with the path bug above already have the
    /// ARM name/URL in `details.json` but still carry the x86_64 artifact
    /// path. Loading them must repair the path, not bail out early just
    /// because an ARM library is present.
    #[cfg(any(
        feature = "simulate_linux_arm64",
        all(target_os = "linux", target_arch = "aarch64")
    ))]
    #[test]
    fn linux_arm_natives_repair_saved_artifact_path() {
        use crate::json::VersionDetails;

        let mut details: VersionDetails = serde_json::from_str(
            r#"{
                "assetIndex": {"id": "29", "sha1": "", "size": 1, "totalSize": 1, "url": "https://example.com/index.json"},
                "assets": "29",
                "downloads": {"client": {"sha1": "", "size": 1, "url": "https://example.com/client.jar"}},
                "id": "26.3",
                "libraries": [{
                    "name": "org.lwjgl:lwjgl:3.4.3:natives-linux-arm64",
                    "rules": [{"action": "allow", "os": {"name": "linux", "arch": "aarch64"}}],
                    "downloads": {"artifact": {
                        "path": "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux.jar",
                        "sha1": "0123456789abcdef0123456789abcdef01234567",
                        "size": 0,
                        "url": "https://build.lwjgl.org/release/3.4.3/bin/lwjgl/lwjgl-natives-linux-arm64.jar"
                    }}
                }],
                "mainClass": "net.minecraft.client.main.Main",
                "releaseTime": "2026-12-24T00:00:00+00:00",
                "time": "2026-12-24T00:00:00+00:00",
                "type": "release"
            }"#,
        )
        .expect("valid version json");

        details.fix();

        let artifact = details.libraries[0]
            .get_artifact()
            .expect("library should have an artifact");
        assert_eq!(
            artifact.get_path(),
            "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-linux-arm64.jar"
        );
    }

    #[test]
    fn lwjgl2_classifiers() {
        let lib = parse(&format!(
            r#"{{"name":"org.lwjgl.lwjgl:lwjgl-platform:2.9.4-nightly-20150209","natives":{{"{OS_NAME}":"natives-{OS_NAME}","{OS_NAME}-arm64":"natives-{OS_NAME}-arm64","{OS_NAME}-arm32":"natives-{OS_NAME}-arm32"}},"downloads":{{"artifact":{{"path":"x","sha1":"","size":1,"url":"https://example.com/x.jar"}},"classifiers":{{"natives-{OS_NAME}":{{"sha1":"","size":1,"url":"https://example.com/natives.jar"}},"natives-{OS_NAME}-arm64":{{"sha1":"","size":1,"url":"https://example.com/natives-arm64.jar"}},"natives-{OS_NAME}-arm32":{{"sha1":"","size":1,"url":"https://example.com/natives-arm32.jar"}}}}}}}}"#
        ));

        assert!(lib.is_allowed());
        let url = lib.get_native_url().expect("native url");
        match Arch::current() {
            Arch::Arm64 => assert!(url.contains("arm64")),
            Arch::Arm32 => assert!(url.contains("arm32")),
            Arch::X86_64 => assert!(!url.contains("arm")),
            _ => {}
        }
    }
}
