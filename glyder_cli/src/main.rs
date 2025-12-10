mod elevation;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use glyder_core::{GamingMode, GlyderCore};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "glyder")]
#[command(about = "PC Gaming Booster - Optimize your gaming experience", long_about = None)]
struct Cli {
    #[arg(long, value_name = "DIR", default_value = ".config/glyder")]
    config_dir: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = "Start the Glyder daemon")]
    Start,

    #[command(about = "Set gaming mode")]
    Mode {
        #[arg(value_name = "MODE")]
        mode: String,
    },

    #[command(about = "List all tweaks")]
    ListTweaks,

    #[command(about = "Activate a tweak (only works for auto mode tweaks)")]
    ActivateTweak {
        #[arg(value_name = "NAME")]
        name: String,
    },

    #[command(about = "Deactivate a tweak (only works for auto mode tweaks)")]
    DeactivateTweak {
        #[arg(value_name = "NAME")]
        name: String,
    },

    #[command(about = "Show current status")]
    Status,
}

fn init_logging() {
    use tracing_subscriber::{
        fmt::{
            format::Writer,
            time::{FormatTime, SystemTime},
            FormatEvent, FormatFields,
        },
        prelude::*,
        EnvFilter,
    };

    struct CleanTargetFormatter;

    impl<S, N> FormatEvent<S, N> for CleanTargetFormatter
    where
        S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
        N: for<'a> FormatFields<'a> + 'static,
    {
        fn format_event(
            &self,
            ctx: &tracing_subscriber::fmt::FmtContext<'_, S, N>,
            mut writer: Writer<'_>,
            event: &tracing::Event<'_>,
        ) -> std::fmt::Result {
            let meta = event.metadata();
            let level = meta.level();
            let target = meta.target();

            let cleaned_target = target.replace("glyder_", "");

            write!(writer, "[")?;
            SystemTime.format_time(&mut writer)?;
            write!(writer, "] ")?;

            let (level_color, level_icon) = match *level {
                tracing::Level::ERROR => ("\x1b[31;1m", "✗"),
                tracing::Level::WARN => ("\x1b[33;1m", "⚠"),
                tracing::Level::INFO => ("\x1b[32;1m", "ℹ"),
                tracing::Level::DEBUG => ("\x1b[36;1m", "🔍"),
                tracing::Level::TRACE => ("\x1b[35;1m", "→"),
            };
            let reset = "\x1b[0m";
            let target_color = "\x1b[90m";

            write!(
                writer,
                "{}{} {}{} {}{}{}: ",
                level_color, level_icon, level, reset, target_color, cleaned_target, reset
            )?;

            ctx.format_fields(writer.by_ref(), event)?;
            writeln!(writer)
        }
    }

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .event_format(CleanTargetFormatter)
                .with_filter(filter),
        )
        .init();
}

#[tokio::main]
async fn main() -> Result<()> {
    init_logging();

    let cli = Cli::parse();
    let config_dir = get_config_dir(&cli.config_dir)?;

    match cli.command {
        Commands::Start => {
            #[cfg(windows)]
            {
                if !elevation::is_elevated().context("Failed to check elevation status")? {
                    tracing::info!("Administrator privileges required. Requesting elevation...");
                    elevation::relaunch_elevated(&config_dir)
                        .context("Failed to relaunch with elevation")?;
                    return Ok(());
                }
            }

            let core = GlyderCore::new(config_dir)?;
            core.run().await?;

            tracing::info!("Glyder daemon running. Press Ctrl+C to stop.");
            tokio::signal::ctrl_c().await?;

            core.shutdown().await?;
        }

        Commands::Mode { mode } => {
            let core = GlyderCore::new(config_dir)?;
            let gaming_mode = match mode.to_lowercase().as_str() {
                "on" => GamingMode::On,
                "off" => GamingMode::Off,
                _ => {
                    eprintln!("Invalid mode. Use: on or off");
                    std::process::exit(1);
                }
            };

            core.set_mode(gaming_mode).await?;
            println!("Gaming mode set to: {:?}", gaming_mode);
        }

        Commands::ListTweaks => {
            let core = GlyderCore::new(config_dir)?;
            let tweaks = core.get_tweaks().await;
            let tweaks_guard = tweaks.read().await;

            println!("Available tweaks:");
            for name in tweaks_guard.list_tweaks() {
                let mode = tweaks_guard.get_tweak_mode(name).unwrap_or(glyder_tweaks::TweakMode::Auto);
                let is_active = tweaks_guard.is_tweak_active(name).unwrap_or(false);
                println!(
                    "  {} [mode: {:?}, active: {}]",
                    name,
                    mode,
                    if is_active { "yes" } else { "no" }
                );
            }
        }

        Commands::ActivateTweak { name } => {
            let core = GlyderCore::new(config_dir)?;
            let tweaks = core.get_tweaks().await;
            let mut tweaks_guard = tweaks.write().await;

            tweaks_guard.activate_tweak(&name)?;
            println!("Tweak '{}' activated", name);
        }

        Commands::DeactivateTweak { name } => {
            let core = GlyderCore::new(config_dir)?;
            let tweaks = core.get_tweaks().await;
            let mut tweaks_guard = tweaks.write().await;

            tweaks_guard.deactivate_tweak(&name)?;
            println!("Tweak '{}' deactivated", name);
        }

        Commands::Status => {
            let core = GlyderCore::new(config_dir)?;
            let mode = core.get_mode().await;

            println!("Glyder Status:");
            println!("  Mode: {:?}", mode);
        }
    }

    Ok(())
}

fn get_config_dir(path: &PathBuf) -> Result<PathBuf> {
    let config_dir = if path.is_absolute() {
        path.clone()
    } else {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join(path)
    };

    if !config_dir.exists() {
        std::fs::create_dir_all(&config_dir)?;
    }

    Ok(config_dir)
}
