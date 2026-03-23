use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use colored::*;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::process::{self, Command, Stdio};
use rand::Rng;
use std::path::Path;
use chrono::{DateTime, Local, Timelike, Duration};

#[derive(Debug, Serialize, Deserialize)]
struct CharacterConfig {
    name: String,
    color: String,
    personality: String,
    #[serde(default)]
    openings: Vec<String>,
    #[serde(default)]
    idle: Vec<String>,
    #[serde(default)]
    annoyed: Vec<String>,
    #[serde(default)]
    spam: Vec<String>,
    #[serde(default)]
    time_aware: HashMap<String, Vec<String>>,
    #[serde(default)]
    wise_advice: HashMap<String, String>,
    #[serde(default)]
    error_specific: HashMap<String, Vec<String>>,
    #[serde(default)]
    observations: Vec<String>,
    #[serde(default)]
    roasts: Vec<String>,
    #[serde(default)]
    advice: Vec<String>,
    #[serde(default)]
    closings: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct CharacterStats {
    patience: i32,
    last_interaction: DateTime<Local>,
    interaction_count: i32,
    #[serde(default)]
    ghosted_until: Option<DateTime<Local>>,
    #[serde(default)]
    last_error: String,
    #[serde(default)]
    last_error_time: Option<DateTime<Local>>,
}

impl Default for CharacterStats {
    fn default() -> Self {
        Self {
            patience: 100,
            last_interaction: Local::now(),
            interaction_count: 0,
            ghosted_until: None,
            last_error: String::new(),
            last_error_time: None,
        }
    }
}

impl CharacterStats {
    fn load(name: &str) -> Self {
        let path = format!(".bore_stats_{}.json", name.to_lowercase());
        if let Ok(content) = fs::read_to_string(path) {
            if let Ok(mut stats) = serde_json::from_str::<Self>(&content) {
                let now = Local::now();
                if let Some(until) = stats.ghosted_until {
                    if now < until {
                        return stats;
                    } else {
                        stats.ghosted_until = None;
                        stats.patience = 20;
                    }
                }
                let mins = (now - stats.last_interaction).num_minutes();
                stats.patience = (stats.patience + mins as i32).min(100);
                return stats;
            }
        }
        Self::default()
    }

    fn save(&self, name: &str) -> Result<()> {
        let path = format!(".bore_stats_{}.json", name.to_lowercase());
        let content = serde_json::to_string(self)?;
        fs::write(path, content)?;
        Ok(())
    }

    fn update(&mut self, is_annoying: bool, current_error: &str) -> bool {
        let now = Local::now();
        let mut is_spam = false;
        if let Some(last_time) = self.last_error_time {
            if self.last_error == current_error && (now - last_time).num_seconds() < 5 {
                is_spam = true;
            }
        }
        if is_spam {
            self.patience -= 30;
        } else if is_annoying {
            self.patience -= 15;
        } else {
            self.patience -= 5;
        }
        if self.patience <= 0 {
            self.patience = 0;
            self.ghosted_until = Some(now + Duration::minutes(10));
        }
        self.last_error = current_error.to_string();
        self.last_error_time = Some(now);
        self.last_interaction = now;
        self.interaction_count += 1;
        is_spam
    }

    fn is_ghosting(&self) -> bool {
        if let Some(until) = self.ghosted_until {
            Local::now() < until
        } else {
            false
        }
    }
}

impl CharacterConfig {
    fn load(name: &str) -> Option<Self> {
        let path = format!("characters/{}.json", name.to_lowercase());
        if let Ok(content) = fs::read_to_string(path) {
            serde_json::from_str(&content).ok()
        } else {
            None
        }
    }

    fn get_color_str(&self, text: &str) -> ColoredString {
        match self.color.to_lowercase().as_str() {
            "red" => text.red(),
            "green" => text.green(),
            "yellow" => text.yellow(),
            "blue" => text.blue(),
            "magenta" => text.magenta(),
            "cyan" => text.cyan(),
            "white" => text.white(),
            _ => text.normal(),
        }
    }

    fn assemble_scold(&self, key_type: &str, stderr: &str, stats: &CharacterStats, is_spam: bool, target_file: &str) -> String {
        let mut rng = rand::thread_rng();
        if is_spam {
            if let Some(spam_quote) = self.spam.choose(&mut rng) {
                return spam_quote.to_string();
            }
        }
        let mut parts = Vec::new();
        if stats.patience < 20 {
            if let Some(annoyed) = self.annoyed.choose(&mut rng) {
                return annoyed.to_string();
            }
        }

        let is_sudo = env::var("SUDO_USER").is_ok() || env::var("USER").unwrap_or_default() == "root";

        let now = chrono::Local::now();
        let hour = now.hour();
        let time_key = match hour {
            0..=4 => Some("late_night"),
            5..=9 => Some("morning"),
            11..=13 => Some("lunch"),
            _ => None,
        };

        if let Some(key) = time_key {
            if let Some(t_quotes) = self.time_aware.get(key) {
                if rng.gen_bool(0.3) {
                    parts.push(t_quotes.choose(&mut rng).unwrap().to_string());
                }
            }
        }

        if parts.is_empty() {
            if let Some(opening) = self.openings.choose(&mut rng) {
                parts.push(opening.to_string());
            }
        }

        let code_quotes = self.error_specific.get(key_type)
            .or_else(|| self.error_specific.get("generic"));
        if let Some(quote) = code_quotes.and_then(|qs| qs.choose(&mut rng)) {
            parts.push(quote.to_string());
        }

        if !stderr.trim().is_empty() && rng.gen_bool(0.7) {
            if let Some(template) = self.observations.choose(&mut rng) {
                let first_line = stderr.lines().next().unwrap_or("").trim();
                parts.push(template.replace("{}", first_line));
            }
        }

        // Advanced Wise Advice
        let mut advised = false;
        if (stderr.contains("Permission denied") || key_type == "exit_13") && is_sudo {
            parts.push(format!("(Wise Ryo: Even with sudo? Impressive. You probably just need to 'chmod +x {}', mainstreamer.)", target_file));
            advised = true;
        } else {
            for (pattern, real_advice) in &self.wise_advice {
                if stderr.contains(pattern) || key_type.contains(pattern) {
                    let advice = real_advice.replace("{}", target_file);
                    parts.push(format!("(Wise Ryo: {})", advice));
                    advised = true;
                    break;
                }
            }
        }

        // Extension check if not advised yet
        if !advised {
            if let Some(ext) = Path::new(target_file).extension() {
                let ext_str = ext.to_string_lossy().to_lowercase();
                match ext_str.as_str() {
                    "py" => parts.push("(Wise Ryo: That's a Python script. Try 'python3 {}' or add a shebang.)".replace("{}", target_file)),
                    "sh" => parts.push("(Wise Ryo: Shell script? Did you forget 'chmod +x {}'?)".replace("{}", target_file)),
                    "js" => parts.push("(Wise Ryo: Node.js? Try 'node {}'.)".replace("{}", target_file)),
                    _ => {}
                }
            }
        }

        if rng.gen_bool(0.4) {
            if let Some(roast) = self.roasts.choose(&mut rng) {
                parts.push(roast.to_string());
            }
        }
        if let Some(closing) = self.closings.choose(&mut rng) {
            parts.push(closing.to_string());
        }
        parts.join(" ")
    }

    fn get_idle_quote(&self, stats: &CharacterStats) -> String {
        let mut rng = rand::thread_rng();
        if stats.patience < 30 {
            self.annoyed.choose(&mut rng).cloned().unwrap_or_else(|| "Go away.".to_string())
        } else {
            self.idle.choose(&mut rng).cloned().unwrap_or_else(|| "I'm busy.".to_string())
        }
    }
}

#[derive(Debug, Parser)]
#[command(name = "bore")]
#[command(about = "A CLI tool that executes code and explains errors with personality.")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
    #[arg(long, global = true)]
    character: Option<String>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    Run {
        #[arg(required = true)]
        file: String,
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        args: Vec<String>,
    },
    Set {
        #[arg(required = true)]
        character: String,
    },
    List,
    Clear,
    Sorry,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let cli_result = Cli::try_parse_from(&args);

    match cli_result {
        Ok(cli) => {
            let char_name = cli.character.as_deref().unwrap_or("ryo");
            let config = CharacterConfig::load(char_name);
            let mut stats = CharacterStats::load(char_name);

            match cli.command {
                Commands::Run { file, args } => {
                    let mut target_file = file.clone();
                    if !target_file.contains('/') && Path::new(&target_file).exists() {
                        target_file = format!("./{}", target_file);
                    }

                    if !stats.is_ghosting() {
                        if let Some(conf) = &config {
                            let prefix = format!("[{}] >", conf.name).bold();
                            println!("{} {} {}", conf.get_color_str(&prefix), target_file.cyan(), args.join(" ").dimmed());
                        }
                    }

                    let mut file_error_key = "generic";
                    if let Ok(metadata) = fs::metadata(&target_file) {
                        if metadata.is_dir() {
                            file_error_key = "is_directory";
                        } else if metadata.len() == 0 {
                            file_error_key = "empty_file";
                        } else if metadata.len() > 1024 * 1024 {
                            file_error_key = "huge_file";
                        }
                    } else {
                        file_error_key = "not_found";
                    }

                    let child_result = Command::new(&target_file)
                        .args(&args)
                        .stdout(Stdio::inherit())
                        .stderr(Stdio::piped())
                        .spawn();

                    match child_result {
                        Ok(mut child) => {
                            let mut stderr_content = String::new();
                            if let Some(mut stderr) = child.stderr.take() {
                                let _ = stderr.read_to_string(&mut stderr_content);
                            }
                            let status = child.wait()?;
                            if !status.success() {
                                eprintln!("{}", stderr_content);
                                if !stats.is_ghosting() {
                                    let is_spam = stats.update(false, &stderr_content);
                                    let _ = stats.save(char_name);
                                    if let Some(conf) = &config {
                                        let name_styled = conf.get_color_str(&conf.name).bold();
                                        let key = format!("exit_{}", status.code().unwrap_or(1));
                                        let message = conf.assemble_scold(&key, &stderr_content, &stats, is_spam, &target_file);
                                        println!("\n{}: \"{}\"", name_styled, message.italic());
                                        if stats.patience < 50 {
                                            println!("{}", conf.get_color_str(&format!("(Patience: {}%)", stats.patience)).dimmed());
                                        }
                                    }
                                }
                                process::exit(status.code().unwrap_or(1));
                            }
                        }
                        Err(e) => {
                            if !stats.is_ghosting() {
                                let is_spam = stats.update(true, &e.to_string());
                                let _ = stats.save(char_name);
                                if let Some(conf) = &config {
                                    let name_styled = conf.get_color_str(&conf.name).bold();
                                    let message = conf.assemble_scold(file_error_key, &e.to_string(), &stats, is_spam, &target_file);
                                    println!("\n{}: \"{}\"", name_styled, message.italic());
                                    if stats.patience < 50 {
                                        println!("{}", conf.get_color_str(&format!("(Patience: {}%)", stats.patience)).dimmed());
                                    }
                                }
                            } else {
                                eprintln!("Error: {}", e);
                            }
                            process::exit(1);
                        }
                    }
                }
                Commands::Set { character } => setup_character(&character)?,
                Commands::List => list_characters()?,
                Commands::Clear => clear_all_characters()?,
                Commands::Sorry => {
                    let path = format!(".bore_stats_{}.json", char_name.to_lowercase());
                    let _ = fs::remove_file(path);
                    if let Some(conf) = config {
                        let name_styled = conf.get_color_str(&conf.name).bold();
                        println!("\n{}: \"Whatever. Just don't let it happen again. (Wait, was there 500 yen in that apology?)\"", name_styled);
                    } else {
                        println!("Apology accepted.");
                    }
                }
            }
        }
        Err(e) => {
            let mut char_name = "ryo";
            let mut found = false;
            for i in 0..args.len() {
                if args[i] == "--character" && i + 1 < args.len() {
                    char_name = &args[i+1];
                    found = true;
                    break;
                }
            }
            if found {
                if let Some(conf) = CharacterConfig::load(char_name) {
                    let mut stats = CharacterStats::load(char_name);
                    if stats.is_ghosting() {
                        println!("{}", conf.get_color_str("...").dimmed());
                    } else {
                        stats.update(true, "IDLE_SPAM");
                        let _ = stats.save(char_name);
                        let name_styled = conf.get_color_str(&conf.name).bold();
                        println!("\n{}: \"{}\"", name_styled, conf.get_idle_quote(&stats).italic());
                        if stats.patience < 50 {
                            println!("{}", conf.get_color_str(&format!("(Patience: {}%)", stats.patience)).dimmed());
                        }
                    }
                    process::exit(0);
                }
            }
            e.exit();
        }
    }
    Ok(())
}

fn setup_character(character: &str) -> Result<()> {
    let home_dir = dirs::home_dir().context("Could not find home directory.")?;
    let bin_dir = home_dir.join(".local/bin");
    let marker = "# Created by bore-cli";
    let manifest_path = ".bore_manifest";
    fs::create_dir_all(&bin_dir)?;
    let bore_exe = std::env::current_exe()?;
    let script_content = format!(
        r#"#!/bin/sh
{}
case "$1" in
    sorry|list|clear|set|run)
        "{}" --character "{}" "$@"
        ;;
    "")
        "{}" --character "{}"
        ;;
    *)
        "{}" --character "{}" run "$@"
        ;;
esac
"#,
        marker,
        bore_exe.display(), character,
        bore_exe.display(), character,
        bore_exe.display(), character
    );
    let script_path = bin_dir.join(character);
    fs::write(&script_path, &script_content)?;
    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755))?;
    let mut managed_paths = get_managed_paths(manifest_path);
    let path_str = script_path.to_string_lossy().to_string();
    if !managed_paths.contains(&path_str) {
        managed_paths.push(path_str);
        fs::write(manifest_path, managed_paths.join("\n"))?;
    }
    println!("Success! Character {} is now ready and smarter.", character.cyan().bold());
    Ok(())
}

fn get_managed_paths(manifest_path: &str) -> Vec<String> {
    if let Ok(content) = fs::read_to_string(manifest_path) {
        content.lines().filter(|l| !l.is_empty()).map(|l| l.to_string()).collect()
    } else {
        Vec::new()
    }
}

fn list_characters() -> Result<()> {
    let manifest_path = ".bore_manifest";
    let paths = get_managed_paths(manifest_path);
    if paths.is_empty() {
        println!("No characters managed by bore-cli yet.");
    } else {
        println!("{}", "Managed characters:".bold());
        for path in paths {
            if let Some(name) = std::path::Path::new(&path).file_name() {
                println!(" - {}", name.to_string_lossy().cyan());
            }
        }
    }
    Ok(())
}

fn clear_all_characters() -> Result<()> {
    let manifest_path = ".bore_manifest";
    let marker = "# Created by bore-cli";
    let paths = get_managed_paths(manifest_path);
    for path_str in &paths {
        let path = std::path::Path::new(path_str);
        if path.exists() {
            if let Ok(content) = fs::read_to_string(path) {
                if content.contains(marker) {
                    let _ = fs::remove_file(path);
                    println!("Removed: {}", path.display());
                }
            }
        }
    }
    let _ = fs::remove_file(manifest_path);
    let _ = fs::remove_file(".active_character");
    println!("All managed characters have been cleared.");
    Ok(())
}
