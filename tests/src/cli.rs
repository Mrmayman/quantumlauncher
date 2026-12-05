use ql_core::Loader;

#[derive(clap::Parser)]
#[command(long_about = "A test suite that downloads and launches every version of Minecraft.")]
#[command(author = "Mrmayman")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    #[arg(long)]
    #[arg(help = "Test a specific version from the manifest")]
    pub specific: Option<String>,
    #[arg(long, conflicts_with = "only_lwjgl3")]
    #[arg(help = "Only test legacy LWJGL2-based versions (1.12.2 and below)")]
    pub only_lwjgl2: bool,
    #[arg(long, conflicts_with = "only_lwjgl2")]
    #[arg(help = "Only test LWJGL3-based versions")]
    pub only_lwjgl3: bool,
    #[arg(long)]
    #[arg(help = "Redownload instances even if they were already downloaded")]
    pub redownload: bool,
    #[arg(long)]
    #[arg(help = "Only test this many versions (after filtering)")]
    pub limit: Option<usize>,
    #[arg(long)]
    #[arg(help = "Skip this many versions (after filtering)")]
    pub offset: Option<usize>,
    #[arg(long)]
    #[arg(help = "How long to wait for a window, per instance, before giving up (default: 60).")]
    pub timeout: Option<f32>,
    #[arg(long, value_delimiter = ',')]
    #[arg(
        help = "Loaders to test, comma separated: fabric,forge,neoforge,quilt (default: all). Use 'none' for vanilla only"
    )]
    pub loader: Option<Vec<String>>,
    #[arg(short, long)]
    #[arg(help = "See all the logs to diagnose issues")]
    pub verbose: bool,
    #[arg(long)]
    #[arg(help = "Ignore failures and continue running tests till the end")]
    pub ignore_fails: bool,
}

#[derive(clap::Subcommand)]
pub enum Command {
    /// Delete all downloaded test files and print the freed space
    Clean,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TestLoader {
    Fabric,
    Forge,
    NeoForge,
    Quilt,
}

impl TestLoader {
    pub const ALL: [Self; 4] = [Self::Fabric, Self::Forge, Self::NeoForge, Self::Quilt];

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "fabric" => Some(Self::Fabric),
            "forge" => Some(Self::Forge),
            "neoforge" => Some(Self::NeoForge),
            "quilt" => Some(Self::Quilt),
            _ => None,
        }
    }

    pub fn to_loader(self) -> Loader {
        match self {
            Self::Fabric => Loader::Fabric,
            Self::Forge => Loader::Forge,
            Self::NeoForge => Loader::NeoForge,
            Self::Quilt => Loader::Quilt,
        }
    }
}

impl std::fmt::Display for TestLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Fabric => "fabric",
            Self::Forge => "forge",
            Self::NeoForge => "neoforge",
            Self::Quilt => "quilt",
        })
    }
}

pub fn parse_loaders(raw: Option<Vec<String>>) -> Result<Vec<TestLoader>, String> {
    let Some(raw) = raw else {
        return Ok(TestLoader::ALL.to_vec());
    };

    if raw
        .iter()
        .any(|name| name.trim().eq_ignore_ascii_case("none"))
    {
        if raw.len() == 1 {
            return Ok(Vec::new());
        }
        return Err("'none' cannot be combined with other loaders".to_owned());
    }

    let mut loaders = Vec::new();
    for name in raw {
        let loader = TestLoader::from_name(&name).ok_or_else(|| {
            format!("unknown loader: {name} (expected fabric, forge, neoforge, quilt or none)")
        })?;
        if !loaders.contains(&loader) {
            loaders.push(loader);
        }
    }
    Ok(loaders)
}
