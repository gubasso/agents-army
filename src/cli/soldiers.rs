//! The command lines of `open`, `focus`, and `list`.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::Args;
use clap::builder::PossibleValuesParser;
use clap::builder::TypedValueParser as _;

use crate::domain::rank::Rank;

pub fn rank() -> impl clap::builder::TypedValueParser<Value = Rank> {
    PossibleValuesParser::new(Rank::ALL.map(Rank::name))
        .try_map(|text| Rank::parse(&text).ok_or("no rank"))
}

#[derive(Debug, Default, Args)]
#[command(after_help = "\
Exit codes:
  0   a soldier opened, or one of the user already fits
  1   the opening was refused or failed
  2   wrong use
  78  the configuration or a profile holds a mistake")]
pub struct OpenArgs {
    /// The rank of the soldier. For the user, it is `captain` by default.
    #[arg(value_parser = rank())]
    pub rank: Option<Rank>,
    /// A folder of the project. It is the current folder by default.
    pub dir: Option<PathBuf>,
    /// The name of the soldier. By default, it comes from the rank and the project.
    #[arg(long)]
    pub name: Option<String>,
    /// The file with the order, or `-` for stdin. Only the user can leave it out.
    #[arg(long, value_name = "FILE")]
    pub brief: Option<PathBuf>,
    /// The part of the work in one line. An aide and a colonel need one. Other soldiers
    /// can see it while the command runs.
    #[arg(long, allow_hyphen_values = true)]
    pub scope: Option<String>,
    /// The soldier above this one, or `user`. Only the user can give it. By default,
    /// it is the caller, and for a colonel and an aide the general.
    #[arg(long, value_name = "SOLDIER")]
    pub superior: Option<String>,
    /// The id of an agent in `agents.list`. By default, it is the one of the rank.
    #[arg(long)]
    pub agent: Option<String>,
    /// The desktop of the session. A soldier in this terminal keeps it for a later start
    /// in a tab. An aide and a colonel take none, because they open beside their
    /// superior.
    #[arg(long)]
    pub desktop: Option<String>,
    /// Open a soldier also where another one can take the order.
    #[arg(long)]
    pub new: bool,
    /// Run the soldier in this terminal. Only the user can use it.
    #[arg(long, conflicts_with = "tab")]
    pub here: bool,
    /// Run the soldier in a tab.
    #[arg(long)]
    pub tab: bool,
}

#[derive(Debug, Args)]
pub struct StartArgs {
    /// The id of the soldier.
    pub id: String,
    /// The program of the agent and its arguments.
    #[arg(last = true, required = true)]
    pub agent: Vec<OsString>,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0   the tab is in front, or its place was printed
  1   no soldier has the name, or no tab holds it
  2   wrong use
  78  a profile holds a mistake")]
pub struct FocusArgs {
    /// The name of the soldier.
    pub soldier: String,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the list was shown
  1  the command failed
  2  wrong use")]
pub struct ListArgs {
    /// Show only the soldiers whose agent runs.
    #[arg(long)]
    pub live: bool,
    /// Show only the soldiers of the project that holds this folder.
    #[arg(long, value_name = "FOLDER")]
    pub dir: Option<PathBuf>,
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Exit codes:
  0  the soldier was shown
  1  the command failed, the user ran it, or `--rules` found no kept rules
  2  wrong use")]
pub struct WhoamiArgs {
    /// Print the rules that the soldier got last. With `--json`, they stand beside
    /// the soldier and its order.
    #[arg(long)]
    pub rules: bool,
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
}
