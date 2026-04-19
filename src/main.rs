use anyhow::{anyhow, Context as _, Result};
use chrono::{Duration, Utc};
use poise::serenity_prelude as serenity;
use poise::serenity_prelude::Mentionable;
use reqwest::Client as HttpClient;
use rust_mc_status::{McClient, ServerEdition};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, env, fs, path::Path, sync::Arc, time::Duration as StdDuration};
use tokio::sync::RwLock;
use tokio::fs as async_fs;

type Error = anyhow::Error;
type Context<'a> = poise::Context<'a, Data, Error>;

const CONFIG_PATH: &str = "data/config.json";
const SABER_WARRIORS_PATH: &str = "data/saber_warriors.json";
const BOT_OWNER_ID: u64 = 872719848575234078;
/// Change this to your test server’s ID so slash commands register instantly.
const DEV_GUILD_ID: u64 = 1415312768655167510;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct GuildConfig {
    welcome_channel: Option<u64>,
    log_channel: Option<u64>,
    bridge_channel: Option<u64>,
    bridge_name: Option<String>,
    minecraft_host: Option<String>,
    minecraft_type: Option<String>,
    owner_role: Option<u64>,
    #[serde(default)]
    warnings: HashMap<u64, u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ConfigStore {
    guilds: HashMap<u64, GuildConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SaberWarriorsPlayer {
    user_id: u64,
    username: String,
    character: String,
    level: u32,
    experience: u64,
    credits: u64,
    current_planet: String,
    unlocked_characters: Vec<String>,
    abilities: Vec<String>,
    wins: u32,
    losses: u32,
    quests_completed: u32,
    active_quest: Option<String>,
    #[serde(default = "default_max_hp")]
    max_hp: u32,
    #[serde(default = "default_max_hp")]
    current_hp: u32,
    #[serde(default)]
    last_quest_time: u64,
    #[serde(default)]
    story_progress: HashMap<String, StoryProgress>,
}

fn default_max_hp() -> u32 {
    100
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoryProgress {
    character: String,
    current_chapter: usize,
    completed_chapters: Vec<usize>,
    story_level: u32,
    story_complete: bool,
}

#[derive(Debug, Clone)]
struct StoryChapter {
    chapter_num: usize,
    title: String,
    description: String,
    story_text: String,
    chapter_type: ChapterType,
    rewards: ChapterRewards,
}

#[derive(Debug, Clone)]
enum ChapterType {
    Story,
    Battle { opponent: NPCOpponent },
    Choice { options: Vec<StoryChoice> },
    Exploration { location: String, reward_xp: u64 },
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct NPCOpponent {
    name: String,
    level: u32,
    hp: u32,
    abilities: Vec<String>,
    description: String,
    is_boss: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct StoryChoice {
    choice_text: String,
    outcome: String,
    reward: Option<ChapterRewards>,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
struct ChapterRewards {
    xp: u64,
    credits: u64,
    unlocks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SaberWarriorsData {
    players: HashMap<u64, SaberWarriorsPlayer>,
}

impl Default for SaberWarriorsData {
    fn default() -> Self {
        Self {
            players: HashMap::new(),
        }
    }
}

#[derive(Clone)]
struct Data {
    http: HttpClient,
    mc: McClient,
    config: Arc<RwLock<ConfigStore>>,
    saber_warriors: Arc<RwLock<SaberWarriorsData>>,
    prefix: String,
}

impl Data {
    async fn load() -> Result<Self> {
        let _ = dotenvy::dotenv();
        ensure_config_file()?;
        ensure_saber_warriors_file()?;

        let json = fs::read_to_string(CONFIG_PATH)
            .unwrap_or_else(|_| "{\"guilds\":{}}".to_string());
        let config: ConfigStore = serde_json::from_str(&json).unwrap_or_default();

        let sw_json = fs::read_to_string(SABER_WARRIORS_PATH)
            .unwrap_or_else(|_| "{\"players\":{}}".to_string());
        let saber_warriors: SaberWarriorsData = serde_json::from_str(&sw_json).unwrap_or_default();

        Ok(Self {
            http: HttpClient::builder()
                .user_agent("DarknessBot/2.2")
                .build()?,
            mc: McClient::new()
                .with_timeout(StdDuration::from_secs(5))
                .with_max_parallel(10),
            config: Arc::new(RwLock::new(config)),
            saber_warriors: Arc::new(RwLock::new(saber_warriors)),
            prefix: env::var("BOT_PREFIX").unwrap_or_else(|_| "$".to_string()),
        })
    }

    async fn save(&self) -> Result<()> {
        // Serialize data while holding lock, then release before I/O
        let text = {
            let lock = self.config.read().await;
            serde_json::to_string_pretty(&*lock)?
        };
        // Write to file without holding lock (allows concurrent commands)
        async_fs::write(CONFIG_PATH, text).await?;
        Ok(())
    }

    async fn save_saber_warriors(&self) -> Result<()> {
        // Serialize data while holding lock, then release before I/O
        let text = {
            let lock = self.saber_warriors.read().await;
            serde_json::to_string_pretty(&*lock)?
        };
        // Write to file without holding lock (allows concurrent commands)
        async_fs::write(SABER_WARRIORS_PATH, text).await?;
        Ok(())
    }

    async fn get_guild_config(&self, guild_id: u64) -> GuildConfig {
        let mut lock = self.config.write().await;
        lock.guilds.entry(guild_id).or_default().clone()
    }

    async fn update_guild<F>(&self, guild_id: u64, func: F) -> Result<()>
    where
        F: FnOnce(&mut GuildConfig),
    {
        {
            let mut lock = self.config.write().await;
            let cfg = lock.guilds.entry(guild_id).or_default();
            func(cfg);
        }
        self.save().await
    }
}

fn ensure_config_file() -> Result<()> {
    if !Path::new("data").exists() {
        fs::create_dir_all("data")?;
    }
    if !Path::new(CONFIG_PATH).exists() {
        fs::write(CONFIG_PATH, "{\n  \"guilds\": {}\n}\n")?;
    }
    Ok(())
}

fn ensure_saber_warriors_file() -> Result<()> {
    if !Path::new("data").exists() {
        fs::create_dir_all("data")?;
    }
    if !Path::new(SABER_WARRIORS_PATH).exists() {
        fs::write(SABER_WARRIORS_PATH, "{\n  \"players\": {}\n}\n")?;
    }
    Ok(())
}

fn base_embed(
    title: impl Into<String>,
    description: impl Into<String>,
    color: serenity::Colour,
) -> serenity::CreateEmbed {
    serenity::CreateEmbed::new()
        .title(title.into())
        .description(description.into())
        .color(color)
        .footer(serenity::CreateEmbedFooter::new("Darkness Bot"))
        .timestamp(serenity::Timestamp::now())
}

async fn reply_embed(
    ctx: Context<'_>,
    title: impl Into<String>,
    description: impl Into<String>,
    color: serenity::Colour,
) -> Result<()> {
    ctx.send(poise::CreateReply::default().embed(base_embed(title, description, color)))
        .await?;
    Ok(())
}

async fn owner_only(ctx: Context<'_>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let cfg = ctx.data().get_guild_config(guild_id).await;

    let owner_role_id = cfg
        .owner_role
        .ok_or_else(|| anyhow!(
            "Owner role is not configured yet. Run `/setownerrole` first."
        ))?;

    let member = ctx
        .author_member()
        .await
        .context("Could not fetch your server member data")?;

    if member.roles.contains(&serenity::RoleId::new(owner_role_id)) {
        Ok(())
    } else {
        Err(anyhow!("You need the configured owner role to use this command."))
    }
}

async fn bot_owner_only(ctx: Context<'_>) -> Result<()> {
    if ctx.author().id.get() == BOT_OWNER_ID {
        Ok(())
    } else {
        Err(anyhow!("Only the bot owner can use this command."))
    }
}

fn normalize_wiki(game: &str) -> String {
    match game.to_lowercase().replace(' ', "").as_str() {
        "minecraft" => "minecraft".to_string(),
        "doors" => "doors-game".to_string(),
        "geometrydash" | "geometry_dash" | "gd" => "geometry-dash".to_string(),
        other => other.replace('_', "-").to_string(),
    }
}

/* ---------- Commands ---------- */

#[poise::command(prefix_command, slash_command, category = "General")]
async fn ping(ctx: Context<'_>) -> Result<()> {
    reply_embed(
        ctx,
        "Pong",
        format!(
            "Darkness is online and responding.\nPrefix commands use `{}`.\nSlash commands should also work in this server.",
            ctx.data().prefix
        ),
        serenity::Colour::BLURPLE,
    )
    .await
}

#[poise::command(prefix_command, slash_command, category = "General")]
async fn help(ctx: Context<'_>) -> Result<()> {
    let prefix = ctx.data().prefix.clone();

    let embed = base_embed(
        "Darkness command guide",
        format!(
            "Use slash commands like `/ping` or prefix commands like `{0}ping`.\n\
             Below is the full command list grouped by category.",
            prefix
        ),
        serenity::Colour::DARK_PURPLE,
    )
    .fields([
        (
            "General",
            format!(
                "`/ping` or `{0}ping` – Check bot latency and status.\n\
                 `/help` or `{0}help` – Show this command guide.\n\
                 `/wiki <game> <query>` – Search a Fandom wiki and return a summary.\n\
                 `/wikipedia <query>` – Search Wikipedia and return an article summary.\n\
                 `/ask <question>` – Ask the bot a question and get a simple response.\n\
                 `/announce <message>` – Send a cross‑server announcement to linked bridge groups.\n\
                 `/mcstatus` – Show the configured Minecraft server’s online status and latency.\n\
                 `/mcplayers` – Show the current player count and online player names (if available).",
                prefix
            ),
            false,
        ),
        (
            "Setup",
            format!(
                "`/setwelcome <channel>` – Set the channel where welcome messages are posted.\n\
                 `/setlogs <channel>` – Set the channel for moderation and bot logs.\n\
                 `/setbridge <channel> <bridge_name>` – Link this server into a cross‑server announcement group.\n\
                 `/setownerrole <role>` – Set the role required for owner‑only commands.\n\
                 `/setminecraft <host> [server_type>` – Set the Minecraft host (optional type: `java` or `bedrock`).",
            ),
            false,
        ),
        (
            "Moderation",
            format!(
                "`/ban <member> [reason]` – Ban a member from the server.\n\
                 `/mute <member> <minutes> [reason]` – Timeout a member for a set duration.\n\
                 `/unmute <member>` – Remove an active timeout.\n\
                 `/warn <member> [reason]` – Warn a member (3 warnings = kick, 4 = ban).\n\
                 `/warnings <member>` – Check how many warnings a member has.\n\
                 `/clearwarnings <member>` – Clear all warnings for a member.\n\
                 `/purge <amount>` – Delete up to 100 recent messages.\n\
                 `/lock` – Prevent members from sending messages in the current channel.\n\
                 `/unlock` – Restore send‑message permission in the current channel.",
            ),
            false,
        ),
        (
            "Owner‑only",
            format!(
                "`/say <channel> <message>` – Make the bot send a message into another channel.\n\
                 Requires the configured owner role for this server."
            ),
            false,
        ),
        (
            "Bot Owner",
            format!(
                "`/speak <channel> <message>` – Make the bot send a message (bot owner only)."
            ),
            false,
        ),
        (
            "Utility",
            format!(
                "`/settings` – View the current configuration for this server."
            ),
            false,
        ),
        (
            "Fun",
            format!(
                "`/minigame` – Play an interactive Star Wars adventure game!"
            ),
            false,
        ),
        (
            "Saber Warriors",
            format!(
                "`/sw` – Main game menu with interactive buttons. All game features accessed here:\
                 \n  • Start Game - Select your character\
                 \n  • Profile - View your stats and progress\
                 \n  • Balance - Check credits\
                 \n  • Explore - Travel to different planets\
                 \n  • Quest - Complete missions (30min cooldown)\
                 \n  • Shop - Unlock new characters\
                 \n  • Switch - Change active character\
                 \n  • Heal - Restore HP (50 credits)\
                 \n  • Minigame - Quick reaction games\n\n\
                 `/sw_duel @user` – Challenge another player to a turn-based battle."
            ),
            false,
        ),
        (
            "How bridging works",
            "Any message sent in a channel that has been set as a bridge channel\n\
             is automatically forwarded to all other servers that share the same bridge name.\n\
             Use `/setbridge <channel> <group>` on each server you want to link."
                .to_string(),
            false,
        ),
    ]);

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "ADMINISTRATOR", category = "Setup")]
async fn setwelcome(ctx: Context<'_>, channel: serenity::ChannelId) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    ctx.data()
        .update_guild(guild_id, |cfg| cfg.welcome_channel = Some(channel.get()))
        .await?;

    reply_embed(
        ctx,
        "Welcome channel updated",
        format!("Welcome messages will now use <#{}>.", channel.get()),
        serenity::Colour::FOOYOO,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "ADMINISTRATOR", category = "Setup")]
async fn setlogs(ctx: Context<'_>, channel: serenity::ChannelId) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    ctx.data()
        .update_guild(guild_id, |cfg| cfg.log_channel = Some(channel.get()))
        .await?;

    reply_embed(
        ctx,
        "Log channel updated",
        format!("Logs will now go to <#{}>.", channel.get()),
        serenity::Colour::ORANGE,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "ADMINISTRATOR", category = "Setup")]
async fn setbridge(ctx: Context<'_>, channel: serenity::ChannelId, bridge_name: String) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let group = bridge_name.trim().to_lowercase();

    ctx.data()
        .update_guild(guild_id, |cfg| {
            cfg.bridge_channel = Some(channel.get());
            cfg.bridge_name = Some(group.clone());
        })
        .await?;

    reply_embed(
        ctx,
        "Bridge updated",
        format!(
            "This server is now linked through <#{}> in bridge group `{}`.",
            channel.get(),
            group
        ),
        serenity::Colour::DARK_GREEN,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "ADMINISTRATOR", category = "Setup")]
async fn setownerrole<'a>(ctx: Context<'a>, role: serenity::RoleId) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    ctx.data()
        .update_guild(guild_id, |cfg| {
            cfg.owner_role = Some(role.get());
        })
        .await?;

    reply_embed(
        ctx,
        "Owner role updated",
        format!(
            "Owner‑only commands now require <@&{}>.",
            role.get()
        ),
        serenity::Colour::GOLD,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "ADMINISTRATOR", category = "Setup")]
async fn setminecraft(ctx: Context<'_>, host: String, server_type: Option<String>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let kind = server_type.unwrap_or_else(|| "java".to_string()).to_lowercase();

    ctx.data()
        .update_guild(guild_id, |cfg| {
            cfg.minecraft_host = Some(host.clone());
            cfg.minecraft_type = Some(kind.clone());
        })
        .await?;

    reply_embed(
        ctx,
        "Minecraft server updated",
        format!("Host: `{}`\nType: `{}`", host, kind),
        serenity::Colour::DARK_BLUE,
    )
    .await
}

/* ---------- General utilities ---------- */

#[poise::command(prefix_command, slash_command, guild_only, category = "General")]
async fn announce(ctx: Context<'_>, #[rest] message: String) -> Result<()> {
    let source_guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let store = ctx.data().config.read().await.clone();
    let source_cfg = store.guilds.get(&source_guild_id).cloned().unwrap_or_default();

    let bridge_name = source_cfg
        .bridge_name
        .ok_or_else(|| anyhow!("Run `/setbridge` first on this server."))?;

    let source_name = ctx
        .guild()
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "Unknown".to_string());

    let mut delivered = 0u32;

    for gcfg in store.guilds.values() {
        if gcfg.bridge_name.as_deref() != Some(bridge_name.as_str()) {
            continue;
        }

        let Some(channel_id) = gcfg.bridge_channel else { continue; };

        let result = serenity::ChannelId::new(channel_id)
            .send_message(
                ctx.serenity_context(),
                serenity::CreateMessage::new().embed(
                    base_embed("Cross-server announcement", &message, serenity::Colour::DARK_GREEN)
                        .field("From server", source_name.clone(), true)
                        .field("By", ctx.author().name.clone(), true),
                ),
            )
            .await;

        if result.is_ok() {
            delivered += 1;
        }
    }

    reply_embed(
        ctx,
        "Announcement sent",
        format!(
            "Delivered to {} linked server(s) in bridge group `{}`.",
            delivered, bridge_name
        ),
        serenity::Colour::DARK_GREEN,
    )
    .await
}

#[poise::command(prefix_command, slash_command, category = "General")]
async fn wiki(ctx: Context<'_>, game: String, #[rest] query: String) -> Result<()> {
    let wiki = normalize_wiki(&game);
    let api_url = format!("https://{}.fandom.com/api.php", wiki);

    // Search for the page
    let search_json = ctx
        .data()
        .http
        .get(&api_url)
        .query(&[
            ("action", "query"),
            ("list", "search"),
            ("srsearch", query.as_str()),
            ("format", "json"),
            ("srlimit", "1"),
        ])
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;

    let title = search_json["query"]["search"][0]["title"]
        .as_str()
        .ok_or_else(|| anyhow!("No result found on that wiki."))?
        .to_string();

    // Get page content and image
    let page_json = ctx
        .data()
        .http
        .get(&api_url)
        .query(&[
            ("action", "query"),
            ("prop", "extracts|pageimages|info"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("pithumbsize", "500"),
            ("inprop", "url"),
            ("titles", title.as_str()),
            ("format", "json"),
        ])
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;

    let pages = page_json["query"]["pages"]
        .as_object()
        .ok_or_else(|| anyhow!("Wiki response could not be parsed."))?;
    let first = pages
        .values()
        .next()
        .ok_or_else(|| anyhow!("No page details were returned."))?;

    let actual_title = first["title"].as_str().unwrap_or(&title);
    let summary = first["extract"].as_str().unwrap_or("No summary available.");
    let page_url = first["fullurl"]
        .as_str()
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("https://{}.fandom.com/wiki/{}", wiki, actual_title.replace(' ', "_")));
    let thumbnail = first["thumbnail"]["source"].as_str();

    let mut embed = base_embed(
        actual_title,
        summary.chars().take(900).collect::<String>(),
        serenity::Colour::BLUE,
    )
    .url(page_url)
    .footer(serenity::CreateEmbedFooter::new(format!("Source: {}.fandom.com", wiki)));

    if let Some(thumb_url) = thumbnail {
        embed = embed.image(thumb_url);
    }

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

#[poise::command(prefix_command, slash_command, category = "General")]
async fn wikipedia(ctx: Context<'_>, #[rest] query: String) -> Result<()> {
    let api_url = "https://en.wikipedia.org/api/rest_v1/page/summary/";
    let encoded_query = query.replace(' ', "_");
    
    // URL encode the query
    let encoded = encoded_query
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '~' {
                c.to_string()
            } else {
                format!("%{:02X}", c as u8)
            }
        })
        .collect::<String>();
    
    let full_url = format!("{}{}", api_url, encoded);

    let response = ctx
        .data()
        .http
        .get(&full_url)
        .send()
        .await?
        .error_for_status()
        .map_err(|_| anyhow!("No Wikipedia article found for that query."))?
        .json::<serde_json::Value>()
        .await?;

    let title = response["title"]
        .as_str()
        .unwrap_or("Unknown");
    let extract = response["extract"]
        .as_str()
        .unwrap_or("No summary available.");
    let page_url = response["content_urls"]["desktop"]["page"]
        .as_str()
        .unwrap_or("https://en.wikipedia.org");
    let thumbnail = response["thumbnail"]["source"].as_str();

    let mut embed = base_embed(title, extract.chars().take(900).collect::<String>(), serenity::Colour::from_rgb(255, 255, 255))
        .url(page_url)
        .footer(serenity::CreateEmbedFooter::new("Source: Wikipedia"));

    if let Some(thumb_url) = thumbnail {
        embed = embed.thumbnail(thumb_url);
    }

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

#[poise::command(prefix_command, slash_command, category = "General")]
async fn ask(ctx: Context<'_>, #[rest] question: String) -> Result<()> {
    let q = question.to_lowercase();
    
    // Expanded chatbot responses
    let answer = if q.contains("how are you") || q.contains("how r u") {
        Some("I'm doing great! Thanks for asking. I'm here to help you with commands and information. 😊".to_string())
    } else if q.contains("what is your name") || q.contains("who are you") {
        Some("I'm Darkness Bot, a powerful Discord bot with Star Wars games, moderation tools, and wiki searches! 🤖".to_string())
    } else if q.contains("what can you do") || q.contains("what do you do") || q.contains("your features") {
        Some("I can do lots of things!\n\n\
              🎮 **Games:** Saber Warriors - a Star Wars RPG with duels!\n\
              🛡️ **Moderation:** Ban, mute, warn, purge messages\n\
              📚 **Information:** Wiki/Wikipedia searches, Minecraft status\n\
              💬 **Chat:** I can answer questions and have conversations!\n\n\
              Use `/help` to see all commands!".to_string())
    } else if q.contains("saber warriors") || q.contains("star wars game") {
        Some("⚔️ **Saber Warriors** is an epic Star Wars RPG!\n\n\
              • Choose & switch between unlocked characters\n\
              • Duel other players in turn-based combat\n\
              • Complete interactive quest minigames (5 types!)\n\
              • Explore planets and unlock abilities\n\n\
              Start with `/sw` to access the game menu!".to_string())
    } else if q.contains("how to play") || q.contains("how do i play") {
        Some("Here's how to get started:\n\n\
              🎮 **Saber Warriors:** `/sw` to open game menu\n\
              📚 **Wiki Search:** `/search <query>` or `/wiki <game> <query>`\n\
              🎲 **Minigame:** `/minigame` for a Star Wars adventure\n\n\
              Type `/help` to see all available commands!".to_string())
    } else if q.contains("creator") || q.contains("made you") || q.contains("created you") || q.contains("owner") {
        Some("I was created to serve the Darkness community! My owner is the one who commands Darth Revan. 👑".to_string())
    } else if q.contains("meaning of life") {
        Some("42. But seriously, the meaning of life is what you make of it! May the Force be with you. 🌌".to_string())
    } else if q.contains("force") && (q.contains("what") || q.contains("is")) {
        Some("The Force is an energy field created by all living things. It surrounds us, penetrates us, and binds the galaxy together. Choose wisely between the Light and Dark sides! ⚡".to_string())
    } else if q.contains("time") && (q.contains("what") || q.contains("current")) {
        Some(format!("⏰ The current time is: **{}**", chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")))
    } else if q.contains("date") && (q.contains("what") || q.contains("today")) {
        Some(format!("📅 Today's date is: **{}**", chrono::Utc::now().format("%A, %B %d, %Y")))
    } else if q.contains("weather") {
        Some("I don't have access to weather data, but the Force tells me you should check your local weather service! 🌤️".to_string())
    } else if q.contains("joke") || q.contains("funny") || q.contains("make me laugh") {
        let jokes = vec![
            "Why did the Discord bot go to therapy? It had too many unresolved promises! 🤖",
            "Why don't programmers like nature? It has too many bugs! 🐛",
            "How do you comfort a JavaScript bug? You console it! 😄",
            "Why did the database administrator leave his wife? She had one-to-many relationships! 💔",
            "Why did Anakin cross the road? To get to the Dark Side! 🌑",
            "What's a Jedi's favorite car? A Toy-Yoda! 🚗",
            "Why did the Stormtrooper buy an iPhone? Because he couldn't find the Droid he was looking for! 📱",
        ];
        Some(jokes[(chrono::Utc::now().timestamp() as usize) % jokes.len()].to_string())
    } else if q.contains("thank") {
        Some("You're welcome! Happy to help anytime! May the Force be with you! 😊✨".to_string())
    } else if q.contains("love") || q.contains("❤") {
        Some("Aww, I appreciate the sentiment! I'm here to serve the community! 💜⚔️".to_string())
    } else if q.contains("minecraft") {
        Some("🎮 I can check Minecraft servers!\n\n\
              • `/mcstatus` - See server status\n\
              • `/mcplayers` - View online players\n\
              • `/setminecraft` - Configure your server\n\n\
              Set up your server first to use these features!".to_string())
    } else if q.contains("hello") || q.contains("hi ") || q.starts_with("hi") || q == "hey" || q.starts_with("hey ") {
        Some("Hello! 👋 How can I assist you today? Feel free to ask me anything or use `/help` for commands!".to_string())
    } else if q.contains("bye") || q.contains("goodbye") || q.contains("see you") {
        Some("Goodbye! May the Force be with you! Feel free to come back anytime you need help! 👋✨".to_string())
    } else if q.contains("duel") || q.contains("fight") || q.contains("battle") {
        Some("⚔️ Want to duel? Use `/sw_duel @user` to challenge someone to turn-based lightsaber combat! Make sure you've started the game with `/sw_start` first.".to_string())
    } else if q.contains("quest") || (q.contains("how") && q.contains("complete")) {
        Some("📜 **Quests are now interactive minigames!** Use `/sw` and click the Quest button.\n\n\
              **5 Quest Types:**\n\
              🎯 Bounty Hunt - Track down criminals\n\
              🆘 Rescue Mission - Save hostages\n\
              🏺 Artifact Recovery - Ancient temple trials\n\
              🤝 Diplomatic Mission - Negotiate peace\n\
              ⚔️ Combat Trial - Arena champions\n\n\
              ⚠️ **Quests are challenging!** Higher level = better success rate.\n\
              ⏰ **30-minute cooldown** between quests. Use time wisely!".to_string())
    } else if q.contains("level up") || q.contains("how to level") {
        Some("📈 Gain XP and level up by:\n\n\
              • Winning duels (+150 XP)\n\
              • Completing quests\n\
              • Exploring planets (+50 XP)\n\
              • Playing minigames\n\n\
              Higher levels = stronger in combat!".to_string())
    } else if q.contains("credits") && (q.contains("earn") || q.contains("get") || q.contains("how")) {
        Some("💰 Earn credits by:\n\n\
              • Winning duels (+300)\n\
              • Completing quests\n\
              • Playing minigames (+100)\n\n\
              Spend them in `/sw_shop` to unlock new characters!".to_string())
    } else if q.contains("switch") || q.contains("change character") || (q.contains("how") && q.contains("character")) {
        Some("🔄 **Character Switching:**\n\n\
              • Use `/sw_switch` to change your active character\n\
              • You can only switch to characters you've unlocked\n\
              • Each character has unique abilities\n\
              • Unlock more characters in `/sw_shop`\n\n\
              Choose strategically before duels and quests!".to_string())
    } else if q.starts_with("what is") || q.starts_with("what are") || q.starts_with("who is") || q.starts_with("who are") || q.starts_with("define") {
        // Try to answer factual questions using the unified search
        None
    } else if q.contains("help") && !q.contains("command") {
        Some("I'm here to help! 🤗\n\n\
              • Type `/help` for all commands\n\
              • Ask me questions naturally\n\
              • Use `/search <query>` to look things up\n\
              • Try `/sw` to play Saber Warriors!".to_string())
    } else {
        None
    };

    if let Some(response) = answer {
        reply_embed(
            ctx,
            "💬 Darkness Bot",
            response,
            serenity::Colour::DARK_PURPLE,
        )
        .await
    } else {
        // Try to search for an answer using unified search
        let search_query = question
            .trim_start_matches("what is ")
            .trim_start_matches("what are ")
            .trim_start_matches("who is ")
            .trim_start_matches("who are ")
            .trim_start_matches("define ")
            .trim_end_matches('?')
            .trim();

        if search_query.split_whitespace().count() <= 8 && !search_query.is_empty() {
            match fetch_wikipedia_summary(ctx.data(), search_query).await {
                Ok((title, summary, thumbnail)) => {
                    let truncated = if summary.len() > 600 {
                        format!("{}...\n\n💡 Use `/search {}` for more details!", &summary[..600], search_query)
                    } else {
                        summary
                    };
                    
                    let mut embed = base_embed(
                        format!("📚 {}", title),
                        truncated,
                        serenity::Colour::BLURPLE,
                    );
                    
                    if let Some(thumb) = thumbnail {
                        embed = embed.thumbnail(thumb);
                    }
                    
                    ctx.send(poise::CreateReply::default().embed(embed)).await?;
                    Ok(())
                }
                Err(_) => {
                    reply_embed(
                        ctx,
                        "💬 Darkness Bot",
                        format!(
                            "I'm not sure about that. Here are some things you can try:\n\n\
                             🔍 `/search {}` - Search for detailed info\n\
                             📚 `/wiki <game> <query>` - Search game wikis\n\
                             ❓ `/help` - See all commands\n\n\
                             Or ask me about: **time, date, jokes, Saber Warriors, Minecraft**, and more!",
                            search_query
                        ),
                        serenity::Colour::ORANGE,
                    )
                    .await
                }
            }
        } else {
            reply_embed(
                ctx,
                "💬 Darkness Bot",
                "I'm not sure about that. Try asking:\n\n\
                 💭 General questions: *How are you? Tell me a joke!*\n\
                 ⚔️ Game questions: *What is Saber Warriors? How do I duel?*\n\
                 📚 Factual questions: *What is...? Who is...?*\n\
                 🎮 Commands: Type `/help` to see everything!\n\n\
                 Or use `/search <topic>` to look something up!",
                serenity::Colour::DARK_PURPLE,
            )
            .await
        }
    }
}

// Helper function to fetch Wikipedia summaries
async fn fetch_wikipedia_summary(data: &Data, query: &str) -> Result<(String, String, Option<String>)> {
    let api_url = "https://en.wikipedia.org/api/rest_v1/page/summary/";
    let encoded_query = query.replace(' ', "_");
    
    let encoded = encoded_query
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '~' {
                c.to_string()
            } else {
                format!("%{:02X}", c as u8)
            }
        })
        .collect::<String>();
    
    let full_url = format!("{}{}", api_url, encoded);

    let response = data
        .http
        .get(&full_url)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;

    let title = response["title"]
        .as_str()
        .unwrap_or("Unknown")
        .to_string();
    let extract = response["extract"]
        .as_str()
        .unwrap_or("No information available.")
        .to_string();
    let thumbnail = response["thumbnail"]["source"]
        .as_str()
        .map(|s| s.to_string());

    Ok((title, extract, thumbnail))
}

// Unified search command that searches both Wikipedia and can be extended to other sources
#[poise::command(prefix_command, slash_command, category = "General")]
async fn search(ctx: Context<'_>, #[rest] query: String) -> Result<()> {
    // Send "searching" message
    let searching_msg = ctx.send(
        poise::CreateReply::default().embed(
            base_embed(
                "🔍 Searching...",
                format!("Looking up information about: **{}**", query),
                serenity::Colour::BLURPLE,
            )
        )
    ).await?;

    // Try Wikipedia first
    match fetch_wikipedia_summary(ctx.data(), &query).await {
        Ok((title, summary, thumbnail)) => {
            let mut embed = base_embed(
                format!("📚 {}", title),
                if summary.len() > 1500 {
                    format!("{}...\n\n[Read more on Wikipedia](https://en.wikipedia.org/wiki/{})", &summary[..1500], query.replace(' ', "_"))
                } else {
                    summary
                },
                serenity::Colour::from_rgb(255, 255, 255),
            )
            .url(format!("https://en.wikipedia.org/wiki/{}", query.replace(' ', "_")))
            .footer(serenity::CreateEmbedFooter::new("Source: Wikipedia"));

            if let Some(thumb_url) = thumbnail {
                embed = embed.thumbnail(thumb_url);
            }

            searching_msg.edit(ctx, poise::CreateReply::default().embed(embed)).await?;
            Ok(())
        }
        Err(_) => {
            // If Wikipedia fails, provide helpful alternatives
            searching_msg.edit(ctx, poise::CreateReply::default().embed(
                base_embed(
                    "❌ No Results Found",
                    format!(
                        "Couldn't find information about **{}** on Wikipedia.\n\n\
                         Try these alternatives:\n\
                         • Use `/wiki <game> <query>` for game wikis (e.g., `/wiki minecraft torch`)\n\
                         • Rephrase your search query\n\
                         • Ask me with `/ask <question>`\n\n\
                         **Popular game wikis:** minecraft, doors, geometry-dash, roblox",
                        query
                    ),
                    serenity::Colour::RED,
                )
            )).await?;
            Ok(())
        }
    }
}

#[poise::command(prefix_command, slash_command, guild_only, category = "General")]
async fn mcstatus(ctx: Context<'_>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let cfg = ctx.data().get_guild_config(guild_id).await;
    let host = cfg.minecraft_host.ok_or_else(|| anyhow!("Use `/setminecraft` first."))?;

    let edition = match cfg.minecraft_type.unwrap_or_else(|| "java".to_string()).as_str() {
        "bedrock" => ServerEdition::Bedrock,
        _ => ServerEdition::Java,
    };

    // Try to ping the server with better error handling
    let status = match ctx.data().mc.ping(&host, edition).await {
        Ok(s) => s,
        Err(_) => {
            return reply_embed(
                ctx,
                "Minecraft Status - Offline",
                format!(
                    "Unable to connect to the Minecraft server at `{}`.\n\n\
                     Possible reasons:\n\
                     • The server is offline or unreachable\n\
                     • The host address is incorrect\n\
                     • The server is blocking status queries\n\
                     • Network/firewall issues\n\n\
                     Please verify the server address with `/settings`.",
                    host
                ),
                serenity::Colour::RED,
            )
            .await;
        }
    };
    
    let (online, max) = match &status.data {
        rust_mc_status::ServerData::Java(java) => (java.players.online, java.players.max),
        rust_mc_status::ServerData::Bedrock(bedrock) => (
            bedrock.online_players.parse().unwrap_or(0),
            bedrock.max_players.parse().unwrap_or(0),
        ),
    };

    let desc = format!(
        "✅ Server online: {}\n⏱️ Latency: {:.2} ms\n👥 Players: {}/{}\n🎮 Edition: {:?}",
        if status.online { "Yes" } else { "No" },
        status.latency,
        online,
        max,
        edition
    );

    reply_embed(ctx, "Minecraft Server Status", desc, serenity::Colour::DARK_GREEN).await
}

#[poise::command(prefix_command, slash_command, guild_only, category = "General")]
async fn mcplayers(ctx: Context<'_>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let cfg = ctx.data().get_guild_config(guild_id).await;
    let host = cfg.minecraft_host.ok_or_else(|| anyhow!("Use `/setminecraft` first."))?;
    
    // Determine edition from config
    let edition = match cfg.minecraft_type.unwrap_or_else(|| "java".to_string()).as_str() {
        "bedrock" => ServerEdition::Bedrock,
        _ => ServerEdition::Java,
    };
    
    // Try to ping the server with better error handling
    let status = match ctx.data().mc.ping(&host, edition).await {
        Ok(s) => s,
        Err(_) => {
            return reply_embed(
                ctx,
                "Minecraft Server - Offline",
                format!(
                    "Unable to connect to the Minecraft server at `{}`.\n\
                     The server may be offline or unreachable.",
                    host
                ),
                serenity::Colour::RED,
            )
            .await;
        }
    };

    let (online, max, player_names) = match &status.data {
        rust_mc_status::ServerData::Java(java) => {
            let names = if let Some(sample) = &java.players.sample {
                sample.iter().map(|p| p.name.clone()).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            (java.players.online, java.players.max, names)
        }
        rust_mc_status::ServerData::Bedrock(bedrock) => (
            bedrock.online_players.parse().unwrap_or(0),
            bedrock.max_players.parse().unwrap_or(0),
            Vec::new(),
        ),
    };

    let mut description = format!("Players online: **{}** / **{}**", online, max);
    
    if online > 0 && !player_names.is_empty() {
        description.push_str("\n\n**Online Players:**\n");
        for (i, name) in player_names.iter().enumerate() {
            description.push_str(&format!("{}. {}\n", i + 1, name));
        }
    } else if online > 0 && player_names.is_empty() {
        description.push_str("\n\n*Player list not available (server may have disabled it)*");
    }

    reply_embed(
        ctx,
        "👥 Minecraft Players",
        description,
        serenity::Colour::DARK_GREEN,
    )
    .await
}

/* ---------- Moderation ---------- */

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "BAN_MEMBERS", category = "Moderation")]
async fn ban(ctx: Context<'_>, member: serenity::Member, reason: Option<String>) -> Result<()> {
    let why = reason.unwrap_or_else(|| "No reason provided".to_string());
    member.ban_with_reason(ctx.serenity_context(), 0, &why).await?;

    reply_embed(
        ctx,
        "Member banned",
        format!("{} was banned.\nReason: {}", member.mention(), why),
        serenity::Colour::DARK_RED,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MODERATE_MEMBERS", category = "Moderation")]
async fn mute(ctx: Context<'_>, mut member: serenity::Member, minutes: i64, reason: Option<String>) -> Result<()> {
    let clamped = minutes.clamp(1, 40320);
    let until = Utc::now() + Duration::minutes(clamped);
    let timestamp = serenity::Timestamp::from_unix_timestamp(until.timestamp())?;

    member
        .disable_communication_until_datetime(ctx.serenity_context(), timestamp)
        .await?;

    let why = reason.unwrap_or_else(|| "No reason provided".to_string());

    reply_embed(
        ctx,
        "Member muted",
        format!(
            "{} was muted for {} minute(s).\nReason: {}",
            member.mention(),
            clamped,
            why
        ),
        serenity::Colour::ORANGE,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MODERATE_MEMBERS", category = "Moderation")]
async fn unmute(ctx: Context<'_>, mut member: serenity::Member) -> Result<()> {
    member.enable_communication(ctx.serenity_context()).await?;

    reply_embed(
        ctx,
        "Member unmuted",
        format!("{} can talk again.", member.mention()),
        serenity::Colour::FOOYOO,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MANAGE_MESSAGES", category = "Moderation")]
async fn purge(ctx: Context<'_>, amount: u8) -> Result<()> {
    let limit = amount.clamp(1, 100);

    let messages = ctx
        .channel_id()
        .messages(ctx.serenity_context(), serenity::GetMessages::new().limit(limit))
        .await?;

    let ids = messages.into_iter().map(|m| m.id).collect::<Vec<_>>();

    if !ids.is_empty() {
        ctx.channel_id().delete_messages(ctx.serenity_context(), ids).await?;
    }

    reply_embed(
        ctx,
        "Messages removed",
        format!("Deleted up to {} message(s).", limit),
        serenity::Colour::ORANGE,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MANAGE_CHANNELS", category = "Moderation")]
async fn lock(ctx: Context<'_>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?;
    let everyone = serenity::RoleId::new(guild_id.get());

    ctx.channel_id()
        .create_permission(
            ctx.serenity_context(),
            serenity::PermissionOverwrite {
                allow: serenity::Permissions::empty(),
                deny: serenity::Permissions::SEND_MESSAGES,
                kind: serenity::PermissionOverwriteType::Role(everyone),
            },
        )
        .await?;

    reply_embed(
        ctx,
        "Channel locked",
        "Members can no longer send messages here.",
        serenity::Colour::DARKER_GREY,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MANAGE_CHANNELS", category = "Moderation")]
async fn unlock(ctx: Context<'_>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?;
    let everyone = serenity::RoleId::new(guild_id.get());

    ctx.channel_id()
        .create_permission(
            ctx.serenity_context(),
            serenity::PermissionOverwrite {
                allow: serenity::Permissions::SEND_MESSAGES,
                deny: serenity::Permissions::empty(),
                kind: serenity::PermissionOverwriteType::Role(everyone),
            },
        )
        .await?;

    reply_embed(
        ctx,
        "Channel unlocked",
        "Members can send messages again.",
        serenity::Colour::FOOYOO,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MODERATE_MEMBERS", category = "Moderation")]
async fn warn(ctx: Context<'_>, member: serenity::Member, reason: Option<String>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let user_id = member.user.id.get();
    let why = reason.unwrap_or_else(|| "No reason provided".to_string());

    // Get current warning count
    let warning_count = {
        let mut lock = ctx.data().config.write().await;
        let cfg = lock.guilds.entry(guild_id).or_default();
        let count = cfg.warnings.entry(user_id).or_insert(0);
        *count += 1;
        *count
    };

    // Save the updated config
    ctx.data().save().await?;

    // Take action based on warning count
    if warning_count >= 4 {
        // Ban on 4th warning
        member.ban_with_reason(ctx.serenity_context(), 0, &format!("Received 4 warnings. Last reason: {}", why)).await?;
        
        // Clear warnings after ban
        {
            let mut lock = ctx.data().config.write().await;
            if let Some(cfg) = lock.guilds.get_mut(&guild_id) {
                cfg.warnings.remove(&user_id);
            }
        }
        ctx.data().save().await?;

        reply_embed(
            ctx,
            "⛔ Member Banned",
            format!(
                "{} has been **banned** after receiving their 4th warning.\nReason: {}",
                member.mention(),
                why
            ),
            serenity::Colour::DARK_RED,
        )
        .await
    } else if warning_count >= 3 {
        // Kick on 3rd warning
        member.kick_with_reason(ctx.serenity_context(), &format!("Received 3 warnings. Last reason: {}", why)).await?;
        
        // Don't clear warnings on kick, so if they rejoin and get warned again, they get banned
        reply_embed(
            ctx,
            "🚪 Member Kicked",
            format!(
                "{} has been **kicked** after receiving their 3rd warning.\nReason: {}\n\n⚠️ If they return and receive another warning, they will be banned.",
                member.mention(),
                why
            ),
            serenity::Colour::RED,
        )
        .await
    } else {
        // Just a warning
        reply_embed(
            ctx,
            "⚠️ Member Warned",
            format!(
                "{} has been warned.\nReason: {}\n\n**Warning count: {}/3**\n*3 warnings = kick, 4 warnings = ban*",
                member.mention(),
                why,
                warning_count
            ),
            serenity::Colour::ORANGE,
        )
        .await
    }
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MODERATE_MEMBERS", category = "Moderation")]
async fn clearwarnings(ctx: Context<'_>, member: serenity::Member) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let user_id = member.user.id.get();

    let previous_count = {
        let mut lock = ctx.data().config.write().await;
        if let Some(cfg) = lock.guilds.get_mut(&guild_id) {
            cfg.warnings.remove(&user_id).unwrap_or(0)
        } else {
            0
        }
    };

    ctx.data().save().await?;

    reply_embed(
        ctx,
        "✅ Warnings Cleared",
        format!(
            "Cleared {} warning(s) for {}.",
            previous_count,
            member.mention()
        ),
        serenity::Colour::FOOYOO,
    )
    .await
}

#[poise::command(prefix_command, slash_command, guild_only, required_permissions = "MODERATE_MEMBERS", category = "Moderation")]
async fn warnings(ctx: Context<'_>, member: serenity::Member) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let user_id = member.user.id.get();

    let warning_count = {
        let lock = ctx.data().config.read().await;
        lock.guilds
            .get(&guild_id)
            .and_then(|cfg| cfg.warnings.get(&user_id))
            .copied()
            .unwrap_or(0)
    };

    reply_embed(
        ctx,
        "⚠️ Warning Status",
        format!(
            "{} has **{}** warning(s).\n\n*3 warnings = kick, 4 warnings = ban*",
            member.mention(),
            warning_count
        ),
        if warning_count == 0 {
            serenity::Colour::FOOYOO
        } else if warning_count < 3 {
            serenity::Colour::ORANGE
        } else {
            serenity::Colour::RED
        },
    )
    .await
}

/* ---------- Owner‑only ---------- */

#[poise::command(prefix_command, slash_command, guild_only, category = "Owner")]
async fn say(ctx: Context<'_>, channel: serenity::ChannelId, #[rest] message: String) -> Result<()> {
    owner_only(ctx).await?;
    channel.say(ctx.serenity_context(), message).await?;

    reply_embed(
        ctx,
        "Message sent",
        format!("Delivered your message to <#{}>.", channel.get()),
        serenity::Colour::DARK_GREEN,
    )
    .await
}

#[poise::command(prefix_command, slash_command, category = "Bot Owner")]
async fn speak(ctx: Context<'_>, channel: serenity::ChannelId, #[rest] message: String) -> Result<()> {
    bot_owner_only(ctx).await?;
    channel.say(ctx.serenity_context(), message).await?;

    reply_embed(
        ctx,
        "Message sent",
        format!("Delivered your message to <#{}>.", channel.get()),
        serenity::Colour::DARK_PURPLE,
    )
    .await
}

/* ---------- Utility ---------- */

#[poise::command(prefix_command, slash_command, category = "Fun")]
async fn minigame(ctx: Context<'_>) -> Result<()> {
    let player = ctx.author().name.clone();
    
    // Start the adventure
    let embed = base_embed(
        "🌌 Star Wars: The Darkness Awakens",
        format!(
            "Welcome, {}!\n\n\
            You are a young Force-sensitive individual who has just discovered your abilities. \
            A mysterious message has led you to a cantina on Tatooine where your destiny awaits.\n\n\
            As you enter the smoky cantina, a hooded figure in the corner beckons you over. \
            They lower their hood to reveal a weathered face with intense eyes.\n\n\
            **\"I've been waiting for you,\"** they say. **\"The Force is strong with you. \
            But strength alone doesn't determine one's path. Choose wisely...\"**\n\n\
            What do you do?",
            player
        ),
        serenity::Colour::DARK_BLUE,
    )
    .field("1️⃣ Light Side", "\"Teach me the ways of the Jedi.\"", false)
    .field("2️⃣ Dark Side", "\"I seek power. Show me the dark side.\"", false)
    .field("3️⃣ Neutral", "\"I make my own path. I trust no one.\"", false);

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    
    // Wait for reaction
    let mut msg = reply.message().await?.into_owned();
    for emoji in &["1️⃣", "2️⃣", "3️⃣"] {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }
    
    // Collect response
    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(60))
        .await;
    
    match reaction {
        Some(reaction) => {
            let emoji_str = reaction.emoji.to_string();
            match emoji_str.as_str() {
                "1️⃣" => light_side_path(ctx, msg).await?,
                "2️⃣" => dark_side_path(ctx, msg).await?,
                "3️⃣" => neutral_path(ctx, msg).await?,
                _ => {
                    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                        .embed(base_embed(
                            "🌌 Game Over",
                            &format!("Unknown choice: {}", emoji_str),
                            serenity::Colour::DARK_GREY,
                        ))
                    ).await?;
                }
            }
        }
        None => {
            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed(
                    "⏰ Time's Up!",
                    "You took too long to respond. The hooded figure left without a word.",
                    serenity::Colour::DARK_GREY,
                ))
            ).await?;
        }
    }
    
    Ok(())
}

async fn light_side_path(ctx: Context<'_>, mut msg: serenity::Message) -> Result<()> {
    let embed = base_embed(
        "✨ Path of the Jedi",
        "**\"Excellent choice,\"** the figure smiles. **\"I am Master Kira, keeper of the ancient Jedi texts.\"**\n\n\
        She hands you a small holocron that glows with blue light.\n\n\
        **\"Your first trial: A group of smugglers has taken a village hostage nearby. \
        You could confront them directly, or use stealth and persuasion to free the hostages.\"**\n\n\
        What is your approach?",
        serenity::Colour::BLUE,
    )
    .field("1️⃣ Diplomacy", "Attempt to negotiate and use the Force to sense their intentions", false)
    .field("2️⃣ Combat", "Ignite your training saber and face them head-on", false);
    
    msg.edit(ctx.serenity_context(), serenity::EditMessage::new().embed(embed)).await?;
    msg.delete_reactions(ctx.serenity_context()).await?;
    
    for emoji in &["1️⃣", "2️⃣"] {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }
    
    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(60))
        .await;
    
    match reaction {
        Some(reaction) => {
            let emoji_str = reaction.emoji.to_string();
            match emoji_str.as_str() {
                "1️⃣" => {
                    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                        .embed(base_embed(
                            "🏆 Victory Through Peace!",
                            "Using patience and the Force, you sense the smugglers' leader is actually being coerced by a crime lord. \
                            You broker a deal that frees both the hostages AND the smugglers from their debt.\n\n\
                            **Master Kira:** \"You have shown wisdom beyond your years. True strength comes from compassion. \
                            The Council will hear of this. Welcome to the Jedi Order, young Peacekeeper.\"\n\n\
                            🌟 **ENDING: Jedi Diplomat** - You've taken your first steps toward becoming a legendary negotiator, \
                            bringing peace to countless worlds through wisdom and understanding.",
                            serenity::Colour::GOLD,
                        ))
                    ).await?;
                }
                "2️⃣" => {
                    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                        .embed(base_embed(
                            "⚔️ Justice Served!",
                            "You charge in, lightsaber blazing! The smugglers are caught off guard. Using your training, \
                            you swiftly disarm them without causing serious harm. The hostages are freed!\n\n\
                            **Master Kira:** \"Brave, but reckless. However, you showed restraint when it mattered. \
                            The Jedi way is not just about avoiding conflict, but ending it swiftly when necessary.\"\n\n\
                            🌟 **ENDING: Jedi Guardian** - You've begun your path as a protector of the innocent, \
                            a warrior-monk who stands between the darkness and those who cannot defend themselves.",
                            serenity::Colour::BLUE,
                        ))
                    ).await?;
                }
                _ => {}
            }
        }
        None => {
            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed("⏰ Time's Up!", "Your hesitation cost lives. The trial has ended.", serenity::Colour::RED))
            ).await?;
        }
    }
    
    msg.delete_reactions(ctx.serenity_context()).await.ok();
    Ok(())
}

async fn dark_side_path(ctx: Context<'_>, mut msg: serenity::Message) -> Result<()> {
    let embed = base_embed(
        "🔴 Path of the Sith",
        "The figure's eyes glow yellow for a moment. **\"Interesting... Most lie about their desires. \
        You speak the truth. I am Darth Vex, and I will show you true power.\"**\n\n\
        Lightning crackles from their fingertips into a training orb.\n\n\
        **\"A Jedi patrol is searching for Force-sensitives in this sector. They will try to take you. \
        You could ambush them now while we have surprise, or let them come and prove your strength in open combat.\"**\n\n\
        How do you claim your power?",
        serenity::Colour::RED,
    )
    .field("1️⃣ Cunning", "Set a trap and strike from the shadows", false)
    .field("2️⃣ Domination", "Face them directly and crush them with raw power", false);
    
    msg.edit(ctx.serenity_context(), serenity::EditMessage::new().embed(embed)).await?;
    msg.delete_reactions(ctx.serenity_context()).await?;
    
    for emoji in &["1️⃣", "2️⃣"] {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }
    
    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(60))
        .await;
    
    match reaction {
        Some(reaction) => {
            let emoji_str = reaction.emoji.to_string();
            match emoji_str.as_str() {
                "1️⃣" => {
                    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                        .embed(base_embed(
                            "🕷️ The Perfect Trap!",
                            "You lure the Jedi into an abandoned warehouse filled with explosive fuel cells. \
                            With a thought, you trigger a cascade of explosions. They never stood a chance.\n\n\
                            **Darth Vex:** \"Excellent! You understand that victory matters more than honor. \
                            The strong survive by any means necessary. You will make a fine apprentice.\"\n\n\
                            ⚡ **ENDING: Sith Assassin** - You embrace the shadows and become a master of deception. \
                            Your enemies never see you coming, and by the time they realize their mistake, it's far too late.",
                            serenity::Colour::DARK_RED,
                        ))
                    ).await?;
                }
                "2️⃣" => {
                    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                        .embed(base_embed(
                            "⚡ Unlimited Power!",
                            "You stride into the open, red lightsaber ignited. The Jedi hesitate, sensing your fury. \
                            You channel your rage into devastating Force lightning, overwhelming their defenses. They flee in terror!\n\n\
                            **Darth Vex:** \"YESSS! Let your anger flow through you! Raw power, unrestrained fury - \
                            this is the true nature of the Force! You shall become my greatest weapon.\"\n\n\
                            ⚡ **ENDING: Sith Juggernaut** - You become a storm of pure destructive power. \
                            Entire fleets turn and flee at the mere mention of your name. The galaxy trembles before your might.",
                            serenity::Colour::DARK_RED,
                        ))
                    ).await?;
                }
                _ => {}
            }
        }
        None => {
            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed("⏰ Time's Up!", "Weakness. You had your chance for power.", serenity::Colour::RED))
            ).await?;
        }
    }
    
    msg.delete_reactions(ctx.serenity_context()).await.ok();
    Ok(())
}

async fn neutral_path(ctx: Context<'_>, mut msg: serenity::Message) -> Result<()> {
    let embed = base_embed(
        "🌠 The Gray Path",
        "The figure laughs heartily. **\"Ha! A free spirit! I like that. Name's Dash, former Jedi turned... entrepreneur. \
        The galaxy isn't black and white, kid. It's all shades of gray.\"**\n\n\
        They toss you a blaster pistol.\n\n\
        **\"Both the Jedi and Sith will hunt you now that you're awakened. But opportunities come from chaos. \
        There's a shipment of valuable kyber crystals being moved tonight. We could steal them to sell, \
        or return them to their rightful owners - a small colony that needs funds.\"**\n\n\
        What's your play?",
        serenity::Colour::PURPLE,
    )
    .field("1️⃣ Profit", "Steal the crystals and sell them on the black market", false)
    .field("2️⃣ Honor", "Help return the crystals to the colony", false);
    
    msg.edit(ctx.serenity_context(), serenity::EditMessage::new().embed(embed)).await?;
    msg.delete_reactions(ctx.serenity_context()).await?;
    
    for emoji in &["1️⃣", "2️⃣"] {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }
    
    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(60))
        .await;
    
    match reaction {
        Some(reaction) => {
            let emoji_str = reaction.emoji.to_string();
            match emoji_str.as_str() {
                "1️⃣" => {
                    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                        .embed(base_embed(
                            "💰 Fortune Favors the Bold!",
                            "You and Dash pull off the perfect heist! Using your Force abilities and his piloting skills, \
                            you escape with the crystals and sell them for a small fortune.\n\n\
                            **Dash:** \"Not bad, kid! With your powers and my connections, we'll be legends! \
                            Who needs temples and empires when you've got freedom and credits?\"\n\n\
                            🚀 **ENDING: Rogue Force User** - You become the most wanted smuggler in the galaxy. \
                            Neither Jedi nor Sith can catch you. You're not a hero or a villain - you're something better: truly free.",
                            serenity::Colour::GOLD,
                        ))
                    ).await?;
                }
                "2️⃣" => {
                    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                        .embed(base_embed(
                            "🌟 A New Hope!",
                            "You convince Dash to help the colony. The grateful colonists offer you a place among them. \
                            You realize you can use the Force to help people without dogma or politics.\n\n\
                            **Dash:** \"Heh, you got a good heart, kid. Maybe there's hope for the galaxy after all. \
                            These people need protection - someone who understands both sides of the Force.\"\n\n\
                            🌟 **ENDING: Independent Guardian** - You forge a new path, using both light and dark when needed. \
                            You protect the innocent without the burden of ancient orders, becoming a beacon of hope in the Outer Rim.",
                            serenity::Colour::TEAL,
                        ))
                    ).await?;
                }
                _ => {}
            }
        }
        None => {
            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed("⏰ Time's Up!", "The opportunity slipped away. The crystals are gone.", serenity::Colour::DARK_GREY))
            ).await?;
        }
    }
    
    msg.delete_reactions(ctx.serenity_context()).await.ok();
    Ok(())
}

/* ---------- Saber Warriors Game ---------- */

fn get_starter_characters() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("Luke Skywalker", "⚔️ Force Push, Lightsaber Strike", "A young farm boy destined for greatness"),
        ("Rey", "⚡ Mind Trick, Staff Combat", "A scavenger with untapped potential"),
        ("Ahsoka Tano", "🌀 Dual Sabers, Force Sense", "A skilled Togruta warrior"),
        ("Obi-Wan Kenobi", "🛡️ Defensive Form, Force Persuasion", "A wise Jedi Master"),
        ("Anakin Skywalker", "⚡ Aggressive Assault, Force Choke", "The Chosen One"),
    ]
}

fn get_unlockable_characters() -> Vec<(&'static str, &'static str, &'static str, u32)> {
    vec![
        ("Yoda", "🌟 Force Mastery, Precognition", "The Grand Master", 2500),
        ("Mace Windu", "💜 Vaapad Form, Shatterpoint", "A legendary Jedi", 3500),
        ("Darth Vader", "⚫ Force Lightning, Sith Rage", "The Dark Lord", 5000),
        ("Darth Maul", "🔴 Double-Bladed Saber, Acrobatics", "Sith assassin", 4000),
        ("Count Dooku", "⚔️ Makashi Form, Force Lightning", "Elegant duelist", 5500),
        ("Kylo Ren", "🔥 Crossguard Saber, Freeze", "Conflicted warrior", 2800),
        ("Qui-Gon Jinn", "🌿 Living Force, Meditation", "Wise mentor", 3200),
        ("Plo Koon", "⚡ Electric Judgment, Flight", "Kel Dor Master", 3800),
    ]
}

fn get_planets() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Tatooine", "🏜️ Desert world with twin suns"),
        ("Coruscant", "🏙️ Galactic capital city-planet"),
        ("Dagobah", "🌿 Swamp planet, strong in the Force"),
        ("Hoth", "❄️ Frozen ice world"),
        ("Endor", "🌲 Forest moon"),
        ("Mustafar", "🌋 Volcanic planet"),
        ("Naboo", "💚 Beautiful grassland planet"),
        ("Kamino", "🌊 Ocean planet"),
    ]
}

fn get_character_storyline(character: &str) -> Vec<StoryChapter> {
    match character {
        "Luke Skywalker" => luke_skywalker_story(),
        "Rey" => rey_story(),
        "Ahsoka Tano" => ahsoka_tano_story(),
        "Obi-Wan Kenobi" => obi_wan_story(),
        "Anakin Skywalker" => anakin_story(),
        "Yoda" => yoda_story(),
        "Mace Windu" => mace_windu_story(),
        "Darth Vader" => darth_vader_story(),
        "Darth Maul" => darth_maul_story(),
        "Count Dooku" => count_dooku_story(),
        "Kylo Ren" => kylo_ren_story(),
        "Qui-Gon Jinn" => qui_gon_story(),
        "Plo Koon" => plo_koon_story(),
        "Darth Revan" => darth_revan_story(),
        _ => vec![],
    }
}

// Story mode functions - comprehensive character storylines
#[allow(dead_code)]
fn luke_skywalker_story() -> Vec<StoryChapter> {
    vec![
        StoryChapter {
            chapter_num: 1,
            title: "The Jedi Path Begins".to_string(),
            description: "Begin your training on Dagobah".to_string(),
            story_text: "After destroying the Death Star, you seek Master Yoda on the swamp planet Dagobah. The Force calls to you through the misty trees. 'A Jedi's strength flows from the Force,' Yoda teaches. 'But beware of the dark side...'".to_string(),
            chapter_type: ChapterType::Story,
            rewards: ChapterRewards { xp: 100, credits: 50, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 2,
            title: "Trial of the Swamp".to_string(),
            description: "Face the dangerous Dragonsnake".to_string(),
            story_text: "Master Yoda sends you into the dark caves for your first trial. A massive Dragonsnake emerges from the murky depths, its serpentine body coiling through the water. This creature will test your newfound skills!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Swamp Dragonsnake".to_string(),
                    level: 5,
                    hp: 150,
                    abilities: vec!["Tail Whip".to_string(), "Venomous Bite".to_string(), "Water Surge".to_string()],
                    description: "Massive serpent from the depths".to_string(),
                    is_boss: false,
                },
            },
            rewards: ChapterRewards { xp: 200, credits: 100, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 3,
            title: "The Dark Cave Vision".to_string(),
            description: "Confront your fears in the Dark Side cave".to_string(),
            story_text: "'In you must go,' Yoda warns, pointing to a cave strong with the Dark Side. Inside, you face your greatest fear - a vision of yourself turned to darkness. This battle will test your very soul!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Dark Reflection".to_string(),
                    level: 8,
                    hp: 200,
                    abilities: vec!["Force Choke".to_string(), "Dark Strike".to_string(), "Shadow Rage".to_string()],
                    description: "Your own corrupted reflection".to_string(),
                    is_boss: false,
                },
            },
            rewards: ChapterRewards { xp: 300, credits: 150, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 4,
            title: "Duel at Cloud City".to_string(),
            description: "Face Darth Vader on Bespin".to_string(),
            story_text: "Your friends are in danger! On Cloud City, Darth Vader awaits. 'The Force is with you, young Skywalker, but you are not a Jedi yet.' Red and blue sabers clash in a duel that will change your destiny forever!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Darth Vader".to_string(),
                    level: 15,
                    hp: 400,
                    abilities: vec!["Force Choke".to_string(), "Saber Throw".to_string(), "Dark Power".to_string(), "Overwhelming Strike".to_string()],
                    description: "The Dark Lord of the Sith".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 500, credits: 300, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 5,
            title: "Return of the Jedi".to_string(),
            description: "Confront the Emperor himself".to_string(),
            story_text: "Aboard the Death Star II, you face Emperor Palpatine. His Force lightning tears through you. But you won't give in to hate. This is your final test - destroy the Sith and bring balance to the Force!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Emperor Palpatine".to_string(),
                    level: 20,
                    hp: 500,
                    abilities: vec!["Force Lightning".to_string(), "Dark Mastery".to_string(), "Sith Sorcery".to_string(), "Unlimited Power".to_string()],
                    description: "Master of the Dark Side".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 1000, credits: 1000, unlocks: vec!["Jedi Master".to_string()] },
        },
    ]
}

#[allow(dead_code)]
fn rey_story() -> Vec<StoryChapter> {
    vec![
        StoryChapter {
            chapter_num: 1,
            title: "Awakening".to_string(),
            description: "Discover your connection to the Force".to_string(),
            story_text: "A scavenger on Jakku, you touch an ancient lightsaber and visions flood your mind. The Force awakens within you - but with it comes danger. The First Order hunts you!".to_string(),
            chapter_type: ChapterType::Story,
            rewards: ChapterRewards { xp: 100, credits: 50, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 2,
            title: "First Order Assault".to_string(),
            description: "Defend against the First Order".to_string(),
            story_text: "Stormtroopers swarm Takodana! You grab the lightsaber - its blue blade ignites for the first time in your hands. The Force guides your movements against the elite commander!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "FO Commander FN-7733".to_string(),
                    level: 6,
                    hp: 180,
                    abilities: vec!["Blaster Barrage".to_string(), "Riot Baton".to_string(), "Tactical Strike".to_string()],
                    description: "Elite First Order trooper".to_string(),
                    is_boss: false,
                },
            },
            rewards: ChapterRewards { xp: 250, credits: 120, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 3,
            title: "Forest Duel".to_string(),
            description: "Face Kylo Ren in combat".to_string(),
            story_text: "In the snowy forest of Starkiller Base, Kylo Ren's unstable blade crackles before you. 'You need a teacher!' he roars. But you have the Force - and hope!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Kylo Ren".to_string(),
                    level: 12,
                    hp: 350,
                    abilities: vec!["Force Freeze".to_string(), "Unstable Strike".to_string(), "Rage Burst".to_string()],
                    description: "Knight of Ren".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 400, credits: 200, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 4,
            title: "Throne Room".to_string(),
            description: "Battle the Praetorian Guards".to_string(),
            story_text: "Snoke is dead by Kylo's hand! But now the Elite Praetorian Guards attack. Their crimson armor and deadly weapons surround you. Fight alongside Kylo to survive!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Praetorian Champion".to_string(),
                    level: 16,
                    hp: 420,
                    abilities: vec!["Dual Blades".to_string(), "Whip Strike".to_string(), "Perfect Defense".to_string()],
                    description: "Elite royal guard".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 600, credits: 400, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 5,
            title: "All the Sith".to_string(),
            description: "Defeat Emperor Palpatine's return".to_string(),
            story_text: "On Exegol, the Emperor reveals the truth - you are his granddaughter! But you reject darkness. With all the Jedi behind you, you rise. 'I am all the Jedi!' The final battle begins!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Darth Sidious Reborn".to_string(),
                    level: 22,
                    hp: 550,
                    abilities: vec!["Chain Lightning".to_string(), "Sith Eternal".to_string(), "Drain Life".to_string(), "Dark Empire".to_string()],
                    description: "The Dark Side embodied".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 1200, credits: 1500, unlocks: vec!["Skywalker".to_string()] },
        },
    ]
}

#[allow(dead_code)]
fn ahsoka_tano_story() -> Vec<StoryChapter> {
    vec![
        StoryChapter {
            chapter_num: 1,
            title: "The Padawan Awakens".to_string(),
            description: "Begin your journey as Anakin's apprentice".to_string(),
            story_text: "Master Skywalker has chosen you as his Padawan. On Christophsis, Separatist droids march toward Republic lines. 'Snips,' Anakin calls you. It's time to prove yourself worthy!".to_string(),
            chapter_type: ChapterType::Story,
            rewards: ChapterRewards { xp: 100, credits: 50, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 2,
            title: "Clash with Ventress".to_string(),
            description: "Face Dooku's deadly assassin".to_string(),
            story_text: "Asajj Ventress appears, twin red sabers blazing. 'A Padawan? This will be quick.' Your dual white blades ignite. She's fast, brutal, and trained in dark arts. Time to show her what you're made of!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Asajj Ventress".to_string(),
                    level: 10,
                    hp: 300,
                    abilities: vec!["Twin Strike".to_string(), "Force Choke".to_string(), "Acrobatic Fury".to_string()],
                    description: "Sith assassin".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 350, credits: 200, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 3,
            title: "The Wrong Jedi".to_string(),
            description: "Betrayed by the Order you serve".to_string(),
            story_text: "Framed for bombing the Temple, the Council you trusted has turned against you. Even Anakin struggles to help. You must fight former allies to uncover the true traitor!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Commander Fox".to_string(),
                    level: 11,
                    hp: 280,
                    abilities: vec!["Stun Blast".to_string(), "Tactical Shot".to_string(), "Shock Grenade".to_string()],
                    description: "Elite clone trooper".to_string(),
                    is_boss: false,
                },
            },
            rewards: ChapterRewards { xp: 400, credits: 250, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 4,
            title: "Siege of Mandalore".to_string(),
            description: "Capture Darth Maul".to_string(),
            story_text: "You've left the Order, but one last mission calls. On Mandalore, Darth Maul waits - mad with visions of Anakin's fall. His power remains devastating. End this threat before darkness consumes everything! ".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Darth Maul".to_string(),
                    level: 18,
                    hp: 480,
                    abilities: vec!["Dual-Blade Fury".to_string(), "Force Scream".to_string(), "Savage Strike".to_string(), "Dark Prophecy".to_string()],
                    description: "The broken Sith Lord".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 700, credits: 500, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 5,
            title: "Twilight of the Apprentice".to_string(),
            description: "Face the monster Anakin became".to_string(),
            story_text: "On Malachor, you discover a horrifying truth. Darth Vader - the Empire's enforcer - is Anakin. Your master. Your friend. His blade crashes against yours. 'Anakin Skywalker was weak. I destroyed him.' You won't leave him. Not this time.".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Darth Vader - Fallen Master".to_string(),
                    level: 21,
                    hp: 520,
                    abilities: vec!["Machine Strike".to_string(), "Force Crush".to_string(), "Dark Memories".to_string(), "Fallen Knight".to_string()],
                    description: "What Anakin became".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 1100, credits: 1200, unlocks: vec!["Fulcrum".to_string()] },
        },
    ]
}

// Simplified stories for other characters
#[allow(dead_code)]
fn obi_wan_story() -> Vec<StoryChapter> {
    create_battle_story("Obi-Wan Kenobi", vec![
        ("Training Days", "Master Qui-Gon trains you on Coruscant", 8, 200),
        ("Duel of the Fates", "Face Darth Maul", 12, 350),
        ("Clone Wars Begin", "Lead troops into battle", 14, 380),
        ("General Grievous", "Duel the cyborg general", 16, 420),
        ("Mustafar Tragedy", "Fight Anakin on the lava planet", 20, 500),
    ])
}

#[allow(dead_code)]
fn anakin_story() -> Vec<StoryChapter> {
    create_battle_story("Anakin Skywalker", vec![
        ("The Chosen One", "Begin Jedi training", 8, 220),
        ("Battle of Geonosis", "Your first real battle", 10, 280),
        ("Count Dooku's Challenge", "Face the Separatist leader", 14, 380),
        ("Visions of Fear", "Nightmares plague your  mind", 16, 410),
        ("Fall to Darkness", "The Emperor offers power", 18, 480),
    ])
}

#[allow(dead_code)]
fn yoda_story() -> Vec<StoryChapter> {
    create_battle_story("Yoda", vec![
        ("900 Years of Wisdom", "Reflect on centuries as Grand Master", 12, 320),
        ("Confronting Darkness", "Battle ancient Sith spirits", 16, 400),
        ("Duel with Dooku", "Face your former apprentice", 18, 450),
        ("The Will of the Force", "Journey to learn immortality", 19, 470),
        ("Emperor's Challenge", "Duel Darth Sidious himself", 22, 550),
    ])
}

#[allow(dead_code)]
fn mace_windu_story() -> Vec<StoryChapter> {
    create_battle_story("Mace Windu", vec![
        ("Shatterpoint Mastery", "Master the unique form", 10, 280),
        ("Jango Fett Duel", "Face the bounty hunter template", 12, 320),
        ("Leading the Order", "Navigate the politics of war", 15, 390),
        ("Capturing the Chancellor", "Storm Palpatine's office", 18, 460),
        ("The Dark Lord Revealed", "Duel Emperor Palpatine",  21, 530),
    ])
}

#[allow(dead_code)]
fn darth_vader_story() -> Vec<StoryChapter> {
    create_battle_story("Darth Vader", vec![
        ("Birth of Darkness", "Rise from Mustafar's ashes", 12, 330),
        ("Jedi Hunter", "Purge the remaining Jedi", 14, 370),
        ("Breaking the Inquisitors", "Train dark warriors", 16, 410),
        ("Cloud City Trap", "Face your son Luke", 18, 450),
        ("Redemption's Call", "Destroy the Emperor", 23, 580),
    ])
}

#[allow(dead_code)]
fn darth_maul_story() -> Vec<StoryChapter> {
    create_battle_story("Darth Maul", vec![
        ("Sith Apprentice", "Train under Sidious", 9, 250),
        ("Hunt the Jedi", "Strike fear across the galaxy", 11, 300),
        ("Severed but Surviving", "Rage keeps you alive", 13, 350),
        ("Criminal Empire", "Unite the underworld", 16, 420),
        ("Final Duel with Kenobi", "Last confrontation", 19, 490),
    ])
}

#[allow(dead_code)]
fn count_dooku_story() -> Vec<StoryChapter> {
    create_battle_story("Count Dooku", vec![
        ("Fallen Master", "Leave the Jedi Order", 11, 300),
        ("Embracing the Dark", "Sidious teaches you Sith ways", 13, 340),
        ("Leader of Separatists", "Wage war on the Republic", 15, 390),
        ("Training Ventress", "Forge your own apprentice", 17, 440),
        ("Final Betrayal", "Sidious orders your death", 20, 510),
    ])
}

#[allow(dead_code)]
fn kylo_ren_story() -> Vec<StoryChapter> {
    create_battle_story("Kylo Ren", vec![
        ("Destruction of the Temple", "Betray Luke and embrace darkness", 10, 290),
        ("Knight of Ren", "Lead Snoke's enforcers", 12, 330),
        ("Hunting the Scavenger", "Track Rey across the galaxy", 14, 370),
        ("Killing the Past", "Strike down Snoke", 17, 440),
        ("Final Choice", "Redemption or power", 19, 490),
    ])
}

#[allow(dead_code)]
fn qui_gon_story() -> Vec<StoryChapter> {
    create_battle_story("Qui-Gon Jinn", vec![
        ("Maverick Jedi", "Follow the Living Force", 9, 260),
        ("Discovering Anakin", "Find the Chosen One", 11, 300),
        ("Duel of the Fates", "Face Darth Maul", 15, 400),
        ("Becoming One", "Path to immortality", 17, 440),
        ("Guiding from Beyond", "Teach Yoda the truth", 18, 460),
    ])
}

#[allow(dead_code)]
fn plo_koon_story() -> Vec<StoryChapter> {
    create_battle_story("Plo Koon", vec![
        ("Electric Judgment Master", "Wield light side lightning", 10, 280),
        ("Discovering Ahsoka", "Find a Togruta with potential", 12, 320),
        ("Starfighter Ace", "Lead clone squadrons", 13, 350),
        ("Battle of Cato Neimoidia", "Greatest aerial combat", 16, 410),
        ("Order 66", "Betrayed by brothers", 19, 480),
    ])
}

#[allow(dead_code)]
fn darth_revan_story() -> Vec<StoryChapter> {
    vec![
        StoryChapter {
            chapter_num: 1,
            title: "Fractured Memories".to_string(),
            description: "Awaken with fragmented memories of power".to_string(),
            story_text: "You awaken aboard the Endar Spire under attack. Your memories are fragmented - flashes of a mask, crimson and violet lightsabers,  vast armies bowing before you. Who were you? What have you forgotten? The Force surges within you, both light and dark, a power unlike any Jedi has ever known.".to_string(),
            chapter_type: ChapterType::Story,
            rewards: ChapterRewards { xp: 150, credits: 100, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 2,
            title: "The Sith Apprentice".to_string(),
            description: "Face Darth Bandon, your former student".to_string(),
            story_text: "As memories return, you remember: you were Darth Revan, Dark Lord of the Sith! And now your former apprentice, Darth Bandon, seeks to destroy you. He wields a double-bladed saber and commands the dark side with terrible fury. He knows your old techniques - but you've evolved beyond them!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Darth Bandon".to_string(),
                    level: 17,
                    hp: 450,
                    abilities: vec!["Double-Saber Assault".to_string(), "Force Scream".to_string(), "Sith Lightning".to_string(), "Dark Rage".to_string()],
                    description: "Your former Sith apprentice".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 600, credits: 400, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 3,
            title: "The Star Forge Vision".to_string(),
            description: "Discover the ancient superweapon you created".to_string(),
            story_text: "Through the Force, visions assault your mind - an ancient space station of impossible power, the Star Forge. You built it in your quest to defeat the True Sith Empire. But its dark side energies corrupted you, turned you into the very thing you fought against. Now you must find it again - but will you use it for good or reclaim your dark empire?".to_string(),
            chapter_type: ChapterType::Story,
            rewards: ChapterRewards { xp: 400, credits: 250, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 4,
            title: "Duel with Malak - Part I".to_string(),
            description: "Face your former friend now consumed by darkness".to_string(),
            story_text: "Darth Malak - once your closest friend, now the reigning Dark Lord taking your place. His jaw is cybernetic from your last battle. 'You are weak, Revan! The Star Forge is mine now! I am the Dark Lord!' His power has grown immense, fed by the Star Forge. This battle will test everything you've learned!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Darth Malak - First Encounter".to_string(),
                    level: 20,
                    hp: 500,
                    abilities: vec!["Force Drain".to_string(), "Saber Throw".to_string(), "Lightning Storm".to_string(), "Dark Heal".to_string()],
                    description: "Your corrupted former friend".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 700, credits: 500, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 5,
            title: "The Ancient Temple".to_string(),
            description: "Learn the truth about the Sith Empire".to_string(),
            story_text: "You discover records of the ancient Sith Empire lurking in Unknown Space - the TRUE threat you originally sought to fight. But in trying to save the galaxy, you fell to darkness. Now you face a choice: reclaim your Sith identity and conquer, or forge a new path that balances light and dark?".to_string(),
            chapter_type: ChapterType::Choice {
                options: vec![
                    StoryChoice {
                        choice_text: "Reclaim the Sith Empire and rule".to_string(),
                        outcome: "You embrace your identity as Darth Revan, Dark Lord of the Sith. With the Star Forge's power, you rebuild your empire. The galaxy will kneel - or burn!".to_string(),
                        reward: Some(ChapterRewards { xp: 500, credits: 800, unlocks: vec!["Dark Lord Title".to_string()] }),
                    },
                    StoryChoice {
                        choice_text: "Reject both Jedi dogma and Sith passion".to_string(),
                        outcome: "You forge your own path, wielding both light and dark. You are neither Jedi nor Sith - you are Revan!".to_string(),
                        reward: Some(ChapterRewards { xp: 500, credits: 600, unlocks: vec!["Grey Jedi Title".to_string()] }),
                    },
                ],
            },
            rewards: ChapterRewards { xp: 0, credits: 0, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 6,
            title: "The Star Forge Awaits".to_string(),
            description: "Battle through legions to reach Malak".to_string(),
            story_text: "You assault the Star Forge, fighting through endless droids and Dark Jedi. The station pulses with dark side energy, empowering your enemies. But you press on - Malak waits in the command center, drawing power from captive Jedi!".to_string(),
            chapter_type: ChapterType::Exploration {
                location: "Star Forge Hangar".to_string(),
                reward_xp: 600,
            },
            rewards: ChapterRewards { xp: 600, credits: 400, unlocks: vec![] },
        },
        StoryChapter {
            chapter_num: 7,
            title: "Final Confrontation - Darth Malak".to_string(),
            description: "End the Sith Civil War once and for all".to_string(),
            story_text: "At the heart of the Star Forge, Darth Malak stands before pods containing captured Jedi. He drains their life force, healing himself. 'I am far more powerful than you can imagine! The Star Forge fuels my strength! You cannot defeat me!' Your lightsabers ignite - purple blade and red blade crossing. This is the final duel. The fate of the galaxy hangs in balance!".to_string(),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: "Darth Malak - Dark Lord of the Sith".to_string(),
                    level: 25,
                    hp: 650,
                    abilities: vec!["Jedi Life Drain".to_string(), "Star Forge Power".to_string(), "Unlimited Hatred".to_string(), "Force Annihilation".to_string()],
                    description: "The ultimate dark side warrior".to_string(),
                    is_boss: true,
                },
            },
            rewards: ChapterRewards { xp: 1500, credits: 2000, unlocks: vec!["Revan Reborn".to_string()] },
        },
    ]
}

// Helper function to create basic stories
#[allow(dead_code)]
fn create_story_chapters(character: &str, chapters: Vec<(&str, &str, u64)>) -> Vec<StoryChapter> {
    chapters.iter().enumerate().map(|(i, (title, desc, xp))| {
        StoryChapter {
            chapter_num: i + 1,
            title: title.to_string(),
            description: desc.to_string(),
            story_text: format!("As {}, you face {}. The Force is with you!", character, desc.to_lowercase()),
            chapter_type: ChapterType::Story,
            rewards: ChapterRewards { xp: *xp, credits: xp / 2, unlocks: vec![] },
        }
    }).collect()
}

// Create stories with battle chapters
#[allow(dead_code)]
fn create_battle_story(character: &str, chapters: Vec<(&str, &str, u32, u32)>) -> Vec<StoryChapter> {
    chapters.iter().enumerate().map(|(i, (title, desc, level, hp))| {
        StoryChapter {
            chapter_num: i + 1,
            title: title.to_string(),
            description: desc.to_string(),
            story_text: format!("As {}, you must overcome this challenge: {}", character, desc),
            chapter_type: ChapterType::Battle {
                opponent: NPCOpponent {
                    name: format!("{} Enemy", title),
                    level: *level,
                    hp: *hp,
                    abilities: vec!["Strike".to_string(), "Force Push".to_string(), "Defense".to_string()],
                    description: desc.to_string(),
                    is_boss: i >= chapters.len() - 2,
                },
            },
            rewards: ChapterRewards { xp: (level * 30) as u64, credits: (level * 20) as u64, unlocks: vec![] },
        }
    }).collect()
}

async fn get_or_create_player(ctx: Context<'_>) -> Result<SaberWarriorsPlayer> {
    let user_id = ctx.author().id.get();
    let mut lock = ctx.data().saber_warriors.write().await;
    
    if let Some(player) = lock.players.get(&user_id) {
        Ok(player.clone())
    } else {
        let player = SaberWarriorsPlayer {
            user_id,
            username: ctx.author().name.clone(),
            character: String::new(),
            level: 1,
            experience: 0,
            credits: 500,
            current_planet: "Tatooine".to_string(),
            unlocked_characters: vec![],
            abilities: vec![],
            wins: 0,
            losses: 0,
            quests_completed: 0,
            active_quest: None,
            max_hp: 100,
            current_hp: 100,
            last_quest_time: 0,
            story_progress: HashMap::new(),
        };
        lock.players.insert(user_id, player.clone());
        drop(lock);
        ctx.data().save_saber_warriors().await?;
        Ok(player)
    }
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors", aliases("saberwarriors"))]
/// Main Saber Warriors game - Access all features through this command
async fn sw(ctx: Context<'_>) -> Result<()> {
    let player = get_or_create_player(ctx).await?;
    
    // Create the main menu embed
    let menu_embed = if player.character.is_empty() {
        base_embed(
            "⚔️ Saber Warriors",
            "Welcome to Saber Warriors! Start your journey by selecting a character.\n\n\
             Click the button below to choose your character and begin!",
            serenity::Colour::BLUE,
        )
    } else {
        base_embed(
            format!("⚔️ Saber Warriors - {}", player.character),
            format!(
                "**Level:** {} | **HP:** {}/{} ❤️ | **Credits:** {} 💰\n\n\
                 Choose an action below:",
                player.level,
                player.current_hp,
                player.max_hp,
                player.credits
            ),
            serenity::Colour::BLUE,
        )
    };

    // Create buttons based on whether player has started
    let components = if player.character.is_empty() {
        vec![serenity::CreateActionRow::Buttons(vec![
            serenity::CreateButton::new("sw_start")
                .label("Start Game")
                .style(serenity::ButtonStyle::Success)
                .emoji(serenity::ReactionType::Unicode("🎮".to_string())),
        ])]
    } else {
        vec![
            serenity::CreateActionRow::Buttons(vec![
                serenity::CreateButton::new("sw_profile")
                    .label("Profile")
                    .style(serenity::ButtonStyle::Primary)
                    .emoji(serenity::ReactionType::Unicode("👤".to_string())),
                serenity::CreateButton::new("sw_balance")
                    .label("Balance")
                    .style(serenity::ButtonStyle::Primary)
                    .emoji(serenity::ReactionType::Unicode("💰".to_string())),
                serenity::CreateButton::new("sw_explore")
                    .label("Explore")
                    .style(serenity::ButtonStyle::Primary)
                    .emoji(serenity::ReactionType::Unicode("🌍".to_string())),
                serenity::CreateButton::new("sw_storyline")
                    .label("Story Mode")
                    .style(serenity::ButtonStyle::Danger)
                    .emoji(serenity::ReactionType::Unicode("📖".to_string())),
            ]),
            serenity::CreateActionRow::Buttons(vec![
                serenity::CreateButton::new("sw_quest")
                    .label("Quest")
                    .style(serenity::ButtonStyle::Primary)
                    .emoji(serenity::ReactionType::Unicode("📜".to_string())),
                serenity::CreateButton::new("sw_shop")
                    .label("Shop")
                    .style(serenity::ButtonStyle::Secondary)
                    .emoji(serenity::ReactionType::Unicode("🏪".to_string())),
                serenity::CreateButton::new("sw_switch")
                    .label("Switch")
                    .style(serenity::ButtonStyle::Secondary)
                    .emoji(serenity::ReactionType::Unicode("🔄".to_string())),
                serenity::CreateButton::new("sw_heal")
                    .label("Heal")
                    .style(serenity::ButtonStyle::Secondary)
                    .emoji(serenity::ReactionType::Unicode("💊".to_string())),
            ]),
            serenity::CreateActionRow::Buttons(vec![
                serenity::CreateButton::new("sw_minigame")
                    .label("Minigame")
                    .style(serenity::ButtonStyle::Secondary)
                    .emoji(serenity::ReactionType::Unicode("🎯".to_string())),
            ]),
        ]
    };

    let reply = ctx.send(
        poise::CreateReply::default()
            .embed(menu_embed)
            .components(components)
    ).await?;

    let message = reply.message().await?.into_owned();

    // Wait for button interaction
    while let Some(interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
        .author_id(ctx.author().id)
        .message_id(message.id)
        .timeout(StdDuration::from_secs(180))
        .filter(move |i| {
            let id = &i.data.custom_id;
            id.starts_with("sw_") || id.starts_with("char_") || id.starts_with("planet_") || 
            id.starts_with("shop_") || id.starts_with("switch_") || id.starts_with("minigame_") || 
            id.starts_with("story_") || id.starts_with("chapter_") || id.starts_with("battle_") || 
            id.starts_with("choice_")
        })
        .await
    {
        let action = interaction.data.custom_id.as_str();
        
        match action {
            "sw_start" => {
                // CHARACTER SELECTION
                let starters = get_starter_characters();
                let mut description = "Choose your starting character:\n\n".to_string();
                
                for (i, (name, abilities, desc)) in starters.iter().enumerate() {
                    description.push_str(&format!("**{}. {}**\n{}\nAbilities: {}\n\n", i + 1, name, desc, abilities));
                }

                let buttons: Vec<_> = starters.iter().enumerate().map(|(i, (name, _, _))| {
                    serenity::CreateButton::new(format!("char_{}", i))
                        .label(name.to_string())
                        .style(serenity::ButtonStyle::Primary)
                }).collect();

                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("⚔️ Character Selection", description, serenity::Colour::BLUE))
                            .components(vec![serenity::CreateActionRow::Buttons(buttons)])
                    ),
                ).await?;
            }
            
            action if action.starts_with("char_") => {
                // CHARACTER SELECTED
                let choice_str = action.strip_prefix("char_").unwrap_or("0");
                let index: usize = choice_str.parse().unwrap_or(0);
                let starters = get_starter_characters();

                if index < starters.len() {
                    let (name, abilities, _) = starters[index];
                    let ability_list: Vec<String> = abilities.split(", ").map(|s| s.to_string()).collect();

                    let mut lock = ctx.data().saber_warriors.write().await;
                    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                        player.character = name.to_string();
                        player.abilities = ability_list.clone();
                        player.unlocked_characters.push(name.to_string());
                    }
                    drop(lock);
                    ctx.data().save_saber_warriors().await?;

                    interaction.create_response(
                        ctx.serenity_context(),
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .embed(base_embed(
                                    "🌟 Character Selected!",
                                    format!(
                                        "You have chosen **{}**!\n\nAbilities: {}\n\nYour journey begins on Tatooine. Use `/sw` to access the game menu!",
                                        name, abilities
                                    ),
                                    serenity::Colour::GOLD,
                                ))
                                .components(vec![])
                        ),
                    ).await?;
                }
                break;
            }

            "sw_profile" => {
                // SHOW PROFILE
                let player = get_or_create_player(ctx).await?;
                
                let abilities_list = player.abilities.iter()
                    .map(|a| format!("• {}", a))
                    .collect::<Vec<_>>()
                    .join("\n");
                
                let characters_list = player.unlocked_characters.iter()
                    .map(|c| format!("• {}", c))
                    .collect::<Vec<_>>()
                    .join("\n");
                
                let description = vec![
                    format!("**Character:** {}", player.character),
                    format!("**Level:** {}", player.level),
                    format!("**HP:** {}/{} ❤️", player.current_hp, player.max_hp),
                    format!("**Experience:** {} XP", player.experience),
                    format!("**Credits:** {} 💰", player.credits),
                    format!("**Current Planet:** {}", player.current_planet),
                    format!("**Record:** {} wins / {} losses", player.wins, player.losses),
                    format!("**Quests Completed:** {}", player.quests_completed),
                    String::new(),
                    format!("**Abilities:**\n{}", abilities_list),
                    String::new(),
                    format!("**Unlocked Characters ({}):**\n{}", player.unlocked_characters.len(), characters_list),
                ].join("\n");
                
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed(
                                format!("⚔️ {} - Profile", player.username),
                                description,
                                serenity::Colour::BLUE,
                            ))
                            .components(vec![])
                    ),
                ).await?;
                break;
            }

            "sw_balance" => {
                // SHOW BALANCE
                let player = get_or_create_player(ctx).await?;
                
                let description = vec![
                    format!("**Character:** {}", player.character),
                    format!("**Credits:** {} 💰", player.credits),
                    String::new(),
                    "💡 **How to earn credits:**".to_string(),
                    "• Win duels (+300)".to_string(),
                    "• Complete quests (varies)".to_string(),
                ].join("\n");
                
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("💰 Balance", description, serenity::Colour::GOLD))
                            .components(vec![])
                    ),
                ).await?;
                break;
            }

            "sw_explore" => {
                // PLANET EXPLORATION
                let player = get_or_create_player(ctx).await?;
                let planets = get_planets();
                let mut description = format!("**Current Location:** {}\n\nAvailable planets to explore:\n\n", player.current_planet);
                
                for (i, (name, desc)) in planets.iter().enumerate() {
                    description.push_str(&format!("**{}. {}** - {}\n", i + 1, name, desc));
                }

                let buttons1: Vec<_> = planets.iter().take(4).enumerate().map(|(i, (name, _))| {
                    serenity::CreateButton::new(format!("planet_{}", i))
                        .label(name.to_string())
                        .style(serenity::ButtonStyle::Primary)
                }).collect();
                
                let buttons2: Vec<_> = planets.iter().skip(4).enumerate().map(|(i, (name, _))| {
                    serenity::CreateButton::new(format!("planet_{}", i + 4))
                        .label(name.to_string())
                        .style(serenity::ButtonStyle::Primary)
                }).collect();
                
                let mut components = vec![serenity::CreateActionRow::Buttons(buttons1)];
                if !buttons2.is_empty() {
                    components.push(serenity::CreateActionRow::Buttons(buttons2));
                }

                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("🌌 Explore the Galaxy", description, serenity::Colour::DARK_BLUE))
                            .components(components)
                    ),
                ).await?;
            }

            action if action.starts_with("planet_") => {
                // PLANET SELECTED
                let choice_str = action.strip_prefix("planet_").unwrap_or("0");
                let index: usize = choice_str.parse().unwrap_or(0);
                let planets = get_planets();

                if index < planets.len() {
                    let (planet_name, _) = planets[index];
                    
                    let mut lock = ctx.data().saber_warriors.write().await;
                    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                        player.current_planet = planet_name.to_string();
                        player.experience += 50;
                        
                        let xp_needed = player.level * 200;
                        if player.experience >= xp_needed as u64 {
                            player.level += 1;
                            player.experience = 0;
                        }
                    }
                    drop(lock);
                    ctx.data().save_saber_warriors().await?;

                    interaction.create_response(
                        ctx.serenity_context(),
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .embed(base_embed(
                                    format!("🚀 Traveled to {}", planet_name),
                                    format!("You have arrived at {}! +50 XP\n\nExplore this planet for quests and challenges!", planet_name),
                                    serenity::Colour::DARK_GREEN,
                                ))
                                .components(vec![])
                        ),
                    ).await?;
                }
                break;
            }

            "sw_storyline" => {
                // STORY MODE - Character selection for story
                let player = get_or_create_player(ctx).await?;
                
                // Build list of char characters owned (including current character)
                let mut available_chars = vec![player.character.clone()];
                for char in &player.unlocked_characters {
                    if !available_chars.contains(char) {
                        available_chars.push(char.clone());
                    }
                }
                
                // Check if Darth Revan is accessible (owner only)
                if ctx.author().id.get() == BOT_OWNER_ID && !available_chars.contains(&"Darth Revan".to_string()) {
                    available_chars.push("Darth Revan".to_string());
                }
                
                let mut description = "Choose a character to experience their story:\n\n".to_string();
                for (i, char_name) in available_chars.iter().enumerate() {
                    let progress = player.story_progress.get(char_name);
                    let status = if let Some(prog) = progress {
                        if prog.story_complete {
                            "✅ Complete".to_string()
                        } else {
                            format!("📖 Chapter {}/{}", prog.current_chapter + 1, get_character_storyline(char_name).len())
                        }
                    } else {
                        "🆕 New".to_string()
                    };
                    
                    description.push_str(&format!("**{}. {}** - {}\n", i + 1, char_name, status));
                }
                
                description.push_str("\n📖 Experience epic storylines with battles, choices, and lore!");
                
                // Create character selection buttons
                let story_buttons: Vec<_> = available_chars.iter().enumerate().map(|(i, char_name)| {
                    serenity::CreateButton::new(format!("story_char_{}", i))
                        .label(char_name.clone())
                        .style(if char_name == "Darth Revan" {
                            serenity::ButtonStyle::Danger
                        } else {
                            serenity::ButtonStyle::Primary
                        })
                }).collect();
                
                let story_rows: Vec<_> = story_buttons.chunks(4).map(|chunk| {
                    serenity::CreateActionRow::Buttons(chunk.to_vec())
                }).collect();
                
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("📖 Story Mode", description, serenity::Colour::DARK_PURPLE))
                            .components(story_rows)
                    ),
                ).await?;
            }
            
            action if action.starts_with("story_char_") => {
                // Character selected for story mode
                let choice_str = action.strip_prefix("story_char_").unwrap_or("0");
                let player = get_or_create_player(ctx).await?;
                
                let mut available_chars = vec![player.character.clone()];
                for char in &player.unlocked_characters {
                    if !available_chars.contains(char) {
                        available_chars.push(char.clone());
                    }
                }
                if ctx.author().id.get() == BOT_OWNER_ID && !available_chars.contains(&"Darth Revan".to_string()) {
                    available_chars.push("Darth Revan".to_string());
                }
                
                let index: usize = choice_str.parse().unwrap_or(0);
                if index >= available_chars.len() {
                    interaction.defer(ctx.serenity_context()).await.ok();
                    continue;
                }
                
                let selected_char = &available_chars[index];
                let storyline = get_character_storyline(selected_char);
                
                if storyline.is_empty() {
                    interaction.create_response(
                        ctx.serenity_context(),
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .embed(base_embed(
                                    "❌ No Story Available",
                                    format!("No storyline is currently available for {}.", selected_char),
                                    serenity::Colour::RED,
                                ))
                                .components(vec![])
                        ),
                    ).await?;
                    break;
                }
                
                // Get or create story progress
                let current_chapter_idx = {
                    let lock = ctx.data().saber_warriors.read().await;
                    if let Some(p) = lock.players.get(&ctx.author().id.get()) {
                        p.story_progress.get(selected_char).map(|prog| prog.current_chapter).unwrap_or(0)
                    } else {
                        0
                    }
                };
                
                if current_chapter_idx >= storyline.len() {
                    interaction.create_response(
                        ctx.serenity_context(),
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .embed(base_embed(
                                    "🏆 Story Complete!",
                                    format!("You've completed the {} storyline! Congratulations!", selected_char),
                                    serenity::Colour::GOLD,
                                ))
                                .components(vec![])
                        ),
                    ).await?;
                    break;
                }
                
                let chapter = &storyline[current_chapter_idx];
                
                // Show chapter intro with "Done Reading" button
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed(
                                format!("📖 Chapter {} - {}", chapter.chapter_num, chapter.title),
                                format!("{}\n\n**Story:**\n{}\n\n_Click 'Done Reading' when ready to continue..._", chapter.description, chapter.story_text),
                                serenity::Colour::DARK_PURPLE,
                            ))
                            .components(vec![
                                serenity::CreateActionRow::Buttons(vec![
                                    serenity::CreateButton::new(format!("chapter_continue_{}", current_chapter_idx))
                                        .label("📚 Done Reading")
                                        .style(serenity::ButtonStyle::Success)
                                ])
                            ])
                    ),
                ).await?;
                
                // Wait for "Done Reading" button click
                if let Some(continue_interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
                    .author_id(ctx.author().id)
                    .channel_id(ctx.channel_id())
                    .timeout(StdDuration::from_secs(300))
                    .filter(move |i| i.data.custom_id.starts_with("chapter_continue_"))
                    .await
                {
                    // User clicked "Done Reading", now handle chapter type
                    match &chapter.chapter_type {
                        ChapterType::Story => {
                            // Story chapter - give rewards
                            let mut lock = ctx.data().saber_warriors.write().await;
                            if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                                player.experience += chapter.rewards.xp;
                                player.credits += chapter.rewards.credits;
                                
                                let progress = player.story_progress.entry(selected_char.clone()).or_insert(StoryProgress {
                                    character: selected_char.clone(),
                                    current_chapter: 0,
                                    completed_chapters: vec![],
                                    story_level: 1,
                                    story_complete: false,
                                });
                                progress.completed_chapters.push(current_chapter_idx);
                                progress.current_chapter = current_chapter_idx + 1;
                                
                                if progress.current_chapter >= storyline.len() {
                                    progress.story_complete = true;
                                }
                            }
                            drop(lock);
                            ctx.data().save_saber_warriors().await?;
                            
                            // Show completion with next chapter button
                            let next_available = current_chapter_idx + 1 < storyline.len();
                            let mut components = vec![];
                            
                            if next_available {
                                components.push(serenity::CreateActionRow::Buttons(vec![
                                    serenity::CreateButton::new(format!("story_char_{}", index))
                                        .label("➡️ Next Chapter")
                                        .style(serenity::ButtonStyle::Primary),
                                    serenity::CreateButton::new("sw_storyline")
                                        .label("📖 Story Menu")
                                        .style(serenity::ButtonStyle::Secondary),
                                ]));
                            }
                            
                            continue_interaction.create_response(
                                ctx.serenity_context(),
                                serenity::CreateInteractionResponse::UpdateMessage(
                                    serenity::CreateInteractionResponseMessage::new()
                                        .embed(base_embed(
                                            "✅ Chapter Complete!",
                                            format!(
                                                "**Chapter {} - {}** ✅\n\n\
                                                 **Rewards Earned:**\n\
                                                 ✨ +{} XP\n\
                                                 💰 +{} Credits\n\n\
                                                 {}",
                                                chapter.chapter_num,
                                                chapter.title,
                                                chapter.rewards.xp,
                                                chapter.rewards.credits,
                                                if next_available { 
                                                    "Ready for the next chapter? 🎯" 
                                                } else { 
                                                    "🏆 **STORYLINE COMPLETE!** You've finished this character's story!" 
                                                }
                                            ),
                                            serenity::Colour::DARK_GREEN,
                                        ))
                                        .components(components)
                                ),
                            ).await?;
                        }
                        ChapterType::Battle { opponent } => {
                            // Show battle preparation screen
                            continue_interaction.create_response(
                                ctx.serenity_context(),
                                serenity::CreateInteractionResponse::UpdateMessage(
                                    serenity::CreateInteractionResponseMessage::new()
                                        .embed(base_embed(
                                            "⚔️ Battle Incoming!",
                                            format!(
                                                "**Enemy Approaching:**\n\
                                                 {} {}\n\n\
                                                 **Level:** {}\n\
                                                 **HP:** {}\n\n\
                                                 {} has challenged you! Prepare for combat!\n\n\
                                                 _Click 'Start Battle' when ready..._",
                                                if opponent.is_boss { "🔴 BOSS:" } else { "⚔️" },
                                                opponent.name,
                                                opponent.level,
                                                opponent.hp,
                                                opponent.name
                                            ),
                                            if opponent.is_boss { serenity::Colour::DARK_RED } else { serenity::Colour::ORANGE },
                                        ))
                                        .components(vec![
                                            serenity::CreateActionRow::Buttons(vec![
                                                serenity::CreateButton::new(format!("battle_start_{}", current_chapter_idx))
                                                    .label("⚔️ Start Battle")
                                                    .style(serenity::ButtonStyle::Danger)
                                            ])
                                        ])
                                ),
                            ).await?;
                            
                            // Wait for battle start
                            if let Some(battle_interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
                                .author_id(ctx.author().id)
                                .channel_id(ctx.channel_id())
                                .timeout(StdDuration::from_secs(120))
                                .filter(move |i| i.data.custom_id.starts_with("battle_start_"))
                                .await
                            {
                                let mut msg = (*battle_interaction.message).clone();
                                battle_interaction.defer(ctx.serenity_context()).await.ok();
                                
                                let player = get_or_create_player(ctx).await?;
                                let victory = start_npc_battle(
                                    ctx,
                                    &mut msg,
                                    player,
                                    opponent.clone(),
                                    chapter.rewards.clone(),
                                ).await?;
                        
                                if victory {
                                    // Update story progress
                                    let mut lock = ctx.data().saber_warriors.write().await;
                                    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                                        let progress = player.story_progress.entry(selected_char.clone()).or_insert(StoryProgress {
                                            character: selected_char.clone(),
                                            current_chapter: 0,
                                            completed_chapters: vec![],
                                            story_level: 1,
                                            story_complete: false,
                                        });
                                        progress.completed_chapters.push(current_chapter_idx);
                                        progress.current_chapter = current_chapter_idx + 1;
                                        
                                        if progress.current_chapter >= storyline.len() {
                                            progress.story_complete = true;
                                        }
                                    }
                                    drop(lock);
                                    ctx.data().save_saber_warriors().await?;
                                    
                                    // Show next chapter options
                                    tokio::time::sleep(StdDuration::from_secs(2)).await;
                                    let next_available = current_chapter_idx + 1 < storyline.len();
                                    let mut components = vec![];
                                    
                                    if next_available {
                                        components.push(serenity::CreateActionRow::Buttons(vec![
                                            serenity::CreateButton::new(format!("story_char_{}", index))
                                                .label("➡️ Next Chapter")
                                                .style(serenity::ButtonStyle::Primary),
                                            serenity::CreateButton::new("sw_storyline")
                                                .label("📖 Story Menu")
                                                .style(serenity::ButtonStyle::Secondary),
                                        ]));
                                    }
                                    
                                    msg.edit(
                                        ctx.serenity_context(),
                                        serenity::EditMessage::new()
                                            .embed(base_embed(
                                                "🏆 Battle Won!",
                                                format!(
                                                    "**Chapter {} - {}** ✅\n\n\
                                                     You defeated **{}**!\n\n\
                                                     {}",
                                                    chapter.chapter_num,
                                                    chapter.title,
                                                    opponent.name,
                                                    if next_available { 
                                                        "Continue the story? ⚔️" 
                                                    } else { 
                                                        "🏆 **STORYLINE COMPLETE!** You've conquered this journey!" 
                                                    }
                                                ),
                                                serenity::Colour::GOLD,
                                            ))
                                            .components(components)
                                    ).await?;
                                }
                            }
                        }
                        ChapterType::Choice { options } => {
                            // Present choices with better formatting
                            let choice_buttons: Vec<_> = options.iter().enumerate().map(|(i, _choice)| {
                                serenity::CreateButton::new(format!("choice_{}_{}", current_chapter_idx, i))
                                    .label(format!("Option {}", i + 1))
                                    .style(serenity::ButtonStyle::Primary)
                            }).collect();
                            
                            let mut choice_desc = format!("**The Story:**\n{}\n\n━━━━━━━━━━━━━━━━\n\n**Your Choices:**\n\n", chapter.story_text);
                            for (i, choice) in options.iter().enumerate() {
                                choice_desc.push_str(&format!("**Option {}.** {}\n\n", i + 1, choice.choice_text));
                            }
                            choice_desc.push_str("_Choose wisely... each path leads to a different fate._");
                            
                            continue_interaction.create_response(
                                ctx.serenity_context(),
                                serenity::CreateInteractionResponse::UpdateMessage(
                                    serenity::CreateInteractionResponseMessage::new()
                                        .embed(base_embed("🔀 Critical Choice", choice_desc, serenity::Colour::DARK_PURPLE))
                                        .components(vec![serenity::CreateActionRow::Buttons(choice_buttons)])
                                ),
                            ).await?;
                            
                            // Wait for choice selection
                            if let Some(choice_interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
                                .author_id(ctx.author().id)
                                .channel_id(ctx.channel_id())
                                .timeout(StdDuration::from_secs(180))
                                .filter(move |i| i.data.custom_id.starts_with(&format!("choice_{}_", current_chapter_idx)))
                                .await
                            {
                                let choice_id = choice_interaction.data.custom_id.clone();
                                let parts: Vec<&str> = choice_id.split('_').collect();
                                let choice_idx: usize = parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
                                
                                if let Some(selected_choice) = options.get(choice_idx) {
                                    // Update progress
                                    let mut lock = ctx.data().saber_warriors.write().await;
                                    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                                        // Give choice-specific rewards if any
                                        if let Some(reward) = &selected_choice.reward {
                                            player.experience += reward.xp;
                                            player.credits += reward.credits;
                                        }
                                        
                                        let progress = player.story_progress.entry(selected_char.clone()).or_insert(StoryProgress {
                                            character: selected_char.clone(),
                                            current_chapter: 0,
                                            completed_chapters: vec![],
                                            story_level: 1,
                                            story_complete: false,
                                        });
                                        progress.completed_chapters.push(current_chapter_idx);
                                        progress.current_chapter = current_chapter_idx + 1;
                                        
                                        if progress.current_chapter >= storyline.len() {
                                            progress.story_complete = true;
                                        }
                                    }
                                    drop(lock);
                                    ctx.data().save_saber_warriors().await?;
                                    
                                    // Show outcome with next chapter button
                                    let next_available = current_chapter_idx + 1 < storyline.len();
                                    let mut components = vec![];
                                    
                                    if next_available {
                                        components.push(serenity::CreateActionRow::Buttons(vec![
                                            serenity::CreateButton::new(format!("story_char_{}", index))
                                                .label("➡️ Continue Story")
                                                .style(serenity::ButtonStyle::Primary),
                                        ]));
                                    }
                                    
                                    choice_interaction.create_response(
                                        ctx.serenity_context(),
                                        serenity::CreateInteractionResponse::UpdateMessage(
                                            serenity::CreateInteractionResponseMessage::new()
                                                .embed(base_embed(
                                                    "✨ Your Choice Has Consequences",
                                                    format!(
                                                        "**You chose:** {}\n\n**Outcome:**\n{}\n\n{}",
                                                        selected_choice.choice_text,
                                                        selected_choice.outcome,
                                                        if next_available {
                                                            "Your journey continues..."
                                                        } else {
                                                            "🏆 **THE END** - Your story is complete!"
                                                        }
                                                    ),
                                                    serenity::Colour::PURPLE,
                                                ))
                                                .components(components)
                                        ),
                                    ).await?;
                                }
                            }
                        }
                        ChapterType::Exploration { location, reward_xp } => {
                            // Exploration chapter with completion button
                            let mut lock = ctx.data().saber_warriors.write().await;
                            if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                                player.experience += reward_xp;
                                player.credits += chapter.rewards.credits;
                                
                                let progress = player.story_progress.entry(selected_char.clone()).or_insert(StoryProgress {
                                    character: selected_char.clone(),
                                    current_chapter: 0,
                                    completed_chapters: vec![],
                                    story_level: 1,
                                    story_complete: false,
                                });
                                progress.completed_chapters.push(current_chapter_idx);
                                progress.current_chapter = current_chapter_idx + 1;
                                
                                if progress.current_chapter >= storyline.len() {
                                    progress.story_complete = true;
                                }
                            }
                            drop(lock);
                            ctx.data().save_saber_warriors().await?;
                            
                            // Show exploration completion
                            let next_available = current_chapter_idx + 1 < storyline.len();
                            let mut components = vec![];
                            
                            if next_available {
                                components.push(serenity::CreateActionRow::Buttons(vec![
                                    serenity::CreateButton::new(format!("story_char_{}", index))
                                        .label("➡️ Continue Journey")
                                        .style(serenity::ButtonStyle::Primary),
                                    serenity::CreateButton::new("sw_storyline")
                                        .label("📖 Story Menu")
                                        .style(serenity::ButtonStyle::Secondary),
                                ]));
                            }
                            
                            continue_interaction.create_response(
                                ctx.serenity_context(),
                                serenity::CreateInteractionResponse::UpdateMessage(
                                    serenity::CreateInteractionResponseMessage::new()
                                        .embed(base_embed(
                                            format!("🌍 {} Explored!", location),
                                            format!(
                                                "{}\n\n**Discovery Rewards:**\n✨ +{} XP\n💰 +{} Credits\n\n{}",
                                                chapter.story_text,
                                                reward_xp,
                                                chapter.rewards.credits,
                                                if next_available {
                                                    "More adventures await! 🗺️"
                                                } else {
                                                    "🏆 **JOURNEY COMPLETE!**"
                                                }
                                            ),
                                            serenity::Colour::TEAL,
                                        ))
                                        .components(components)
                                ),
                            ).await?;
                        }
                    }
                } else {
                    // Timeout on "Done Reading" button
                    break;
                }
                
                break;
            }

            "sw_quest" => {
                // Quest menu - redirect for now
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed(
                                "📜 Quest System",
                                "Use `/sw` and click the Quest button to start an interactive story mission!\n\n\
                                 Quests have a 30-minute cooldown and reward XP and credits.",
                                serenity::Colour::PURPLE,
                            ))
                            .components(vec![])
                    ),
                ).await?;
                break;
            }

            "sw_shop" => {
                // SHOP
                let player = get_or_create_player(ctx).await?;
                let unlockables = get_unlockable_characters();
                let mut description = format!("**Your Credits:** {} 💰\n\n**Available Characters:**\n\n", player.credits);
                
                for (i, (name, abilities, desc, cost)) in unlockables.iter().enumerate() {
                    let owned = player.unlocked_characters.contains(&name.to_string());
                    let status = if owned { "✅ Owned".to_string() } else { format!("💰 {} credits", cost) };
                    description.push_str(&format!("**{}. {}** ({}) - {}\nAbilities: {}\n\n", i + 1, name, status, desc, abilities));
                }

                let buttons1: Vec<_> = unlockables.iter().take(4).enumerate().map(|(i, (name, _, _, cost))| {
                    let is_owned = player.unlocked_characters.contains(&name.to_string());
                    serenity::CreateButton::new(format!("shop_{}", i))
                        .label(if is_owned { 
                            format!("{} ✅", name) 
                        } else { 
                            format!("{} ({})", name, cost) 
                        })
                        .style(if is_owned { 
                            serenity::ButtonStyle::Secondary 
                        } else { 
                            serenity::ButtonStyle::Success 
                        })
                        .disabled(is_owned)
                }).collect();
                
                let buttons2: Vec<_> = unlockables.iter().skip(4).enumerate().map(|(i, (name, _, _, cost))| {
                    let is_owned = player.unlocked_characters.contains(&name.to_string());
                    serenity::CreateButton::new(format!("shop_{}", i + 4))
                        .label(if is_owned { 
                            format!("{} ✅", name) 
                        } else { 
                            format!("{} ({})", name, cost) 
                        })
                        .style(if is_owned { 
                            serenity::ButtonStyle::Secondary 
                        } else { 
                            serenity::ButtonStyle::Success 
                        })
                        .disabled(is_owned)
                }).collect();
                
                let mut components = vec![serenity::CreateActionRow::Buttons(buttons1)];
                if !buttons2.is_empty() {
                    components.push(serenity::CreateActionRow::Buttons(buttons2));
                }

                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("🛒 Character Shop", description, serenity::Colour::GOLD))
                            .components(components)
                    ),
                ).await?;
            }

            action if action.starts_with("shop_") => {
                // CHARACTER PURCHASE
                let choice_str = action.strip_prefix("shop_").unwrap_or("0");
                let index: usize = choice_str.parse().unwrap_or(0);
                let unlockables = get_unlockable_characters();

                if index < unlockables.len() {
                    let (name, abilities, _, cost) = unlockables[index];
                    
                    // Check if already owned
                    {
                        let lock = ctx.data().saber_warriors.read().await;
                        if let Some(player) = lock.players.get(&ctx.author().id.get()) {
                            if player.unlocked_characters.contains(&name.to_string()) {
                                drop(lock);
                                interaction.create_response(
                                    ctx.serenity_context(),
                                    serenity::CreateInteractionResponse::UpdateMessage(
                                        serenity::CreateInteractionResponseMessage::new()
                                            .embed(base_embed("Already Owned", format!("You already own {}!", name), serenity::Colour::ORANGE))
                                            .components(vec![])
                                    ),
                                ).await?;
                                break;
                            }
                        }
                    }
                    
                    // Try to purchase
                    let (success, message, color) = {
                        let mut lock = ctx.data().saber_warriors.write().await;
                        if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                            if player.credits >= cost as u64 {
                                player.credits -= cost as u64;
                                player.unlocked_characters.push(name.to_string());
                                player.character = name.to_string();
                                player.abilities = abilities.split(", ").map(|s| s.to_string()).collect();
                                let remaining = player.credits;
                                (true, format!("You purchased and equipped **{}**!\n\nNew abilities: {}\nRemaining credits: {}", name, abilities, remaining), serenity::Colour::GOLD)
                            } else {
                                let current = player.credits;
                                (false, format!("You need {} credits but only have {}.", cost, current), serenity::Colour::RED)
                            }
                        } else {
                            (false, "Player not found.".to_string(), serenity::Colour::RED)
                        }
                    };
                    
                    if success {
                        ctx.data().save_saber_warriors().await?;
                    }
                    
                    interaction.create_response(
                        ctx.serenity_context(),
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .embed(base_embed(
                                    if success { "✅ Character Unlocked!" } else { "💰 Not Enough Credits" },
                                    message,
                                    color
                                ))
                                .components(vec![])
                        ),
                    ).await?;
                }
                break;
            }

            "sw_switch" => {
                // CHARACTER SWITCHING
                let player = get_or_create_player(ctx).await?;
                
                if player.unlocked_characters.len() <= 1 {
                    interaction.create_response(
                        ctx.serenity_context(),
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .embed(base_embed(
                                    "No Other Characters",
                                    "You only have one character unlocked! Purchase more from the Shop to switch between them.",
                                    serenity::Colour::ORANGE,
                                ))
                                .components(vec![])
                        ),
                    ).await?;
                    break;
                }

                let mut description = format!("**Current Character:** {}\n\nSelect a character to switch to:\n\n", player.character);
                
                let all_chars = {
                    let mut chars = Vec::new();
                    for (name, abilities, desc) in get_starter_characters() {
                        chars.push((name, abilities, desc));
                    }
                    for (name, abilities, desc, _) in get_unlockable_characters() {
                        chars.push((name, abilities, desc));
                    }
                    chars.push(("Darth Revan", "⚫ Force Storm, ⚡ Force Lightning, 🌌 Force Drain, ⚔️ Lightsaber Mastery, 🔮 Battle Meditation", "Legendary Sith Lord"));
                    chars
                };

                let mut available_chars = Vec::new();
                for (i, unlocked_name) in player.unlocked_characters.iter().enumerate() {
                    if let Some((name, abilities, desc)) = all_chars.iter().find(|(n, _, _)| n == unlocked_name) {
                        let current_marker = if unlocked_name == &player.character { " ✅" } else { "" };
                        description.push_str(&format!("**{}. {}**{}\n{}\nAbilities: {}\n\n", i + 1, name, current_marker, desc, abilities));
                        available_chars.push((name, abilities));
                    }
                }

                let mut components = Vec::new();
                for chunk in available_chars.chunks(5) {
                    let buttons: Vec<_> = chunk.iter().enumerate().map(|(idx, (name, _))| {
                        let global_idx = components.len() * 5 + idx;
                        let name_str = (*name).to_string();
                        serenity::CreateButton::new(format!("switch_{}", global_idx))
                            .label(name_str.clone())
                            .style(if player.character == name_str {
                                serenity::ButtonStyle::Success
                            } else {
                                serenity::ButtonStyle::Primary
                            })
                    }).collect();
                    components.push(serenity::CreateActionRow::Buttons(buttons));
                    if components.len() >= 5 {
                        break;
                    }
                }

                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("🔄 Switch Character", description, serenity::Colour::BLUE))
                            .components(components)
                    ),
                ).await?;
            }

            action if action.starts_with("switch_") => {
                // CHARACTER SWITCH SELECTED
                let player = get_or_create_player(ctx).await?;
                let choice_str = action.strip_prefix("switch_").unwrap_or("0");
                let index: usize = choice_str.parse().unwrap_or(0);

                let all_chars = {
                    let mut chars = Vec::new();
                    for (name, abilities, _desc) in get_starter_characters() {
                        chars.push((name, abilities));
                    }
                    for (name, abilities, _desc, _) in get_unlockable_characters() {
                        chars.push((name, abilities));
                    }
                    chars.push(("Darth Revan", "⚫ Force Storm, ⚡ Force Lightning, 🌌 Force Drain, ⚔️ Lightsaber Mastery, 🔮 Battle Meditation"));
                    chars
                };

                let mut available_chars = Vec::new();
                for unlocked_name in &player.unlocked_characters {
                    if let Some((name, abilities)) = all_chars.iter().find(|(n, _)| n == unlocked_name) {
                        available_chars.push((name, abilities));
                    }
                }

                if index < available_chars.len() {
                    let (name, abilities) = available_chars[index];
                    let ability_list: Vec<String> = abilities.split(", ").map(|s| s.to_string()).collect();

                    let mut lock = ctx.data().saber_warriors.write().await;
                    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                        player.character = name.to_string();
                        player.abilities = ability_list;
                    }
                    drop(lock);
                    ctx.data().save_saber_warriors().await?;

                    interaction.create_response(
                        ctx.serenity_context(),
                        serenity::CreateInteractionResponse::UpdateMessage(
                            serenity::CreateInteractionResponseMessage::new()
                                .embed(base_embed(
                                    "✅ Character Switched!",
                                    format!(
                                        "You are now playing as **{}**!\n\nAbilities: {}\n\nUse `/sw` to access the game menu.",
                                        name, abilities
                                    ),
                                    serenity::Colour::FOOYOO,
                                ))
                                .components(vec![])
                        ),
                    ).await?;
                }
                break;
            }

            "sw_heal" => {
                // HEAL
                let (result_title, result_msg, result_color) = {
                    let mut lock = ctx.data().saber_warriors.write().await;
                    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                        if player.current_hp == player.max_hp {
                            ("Already at full health!", "Your HP is already at maximum.".to_string(), serenity::Colour::ORANGE)
                        } else if player.credits >= 50 {
                            player.credits -= 50;
                            player.current_hp = player.max_hp;
                            let hp = player.max_hp;
                            drop(lock);
                            ctx.data().save_saber_warriors().await?;
                            ("✅ Healed!", format!("Restored to {} HP! (-50 credits)", hp), serenity::Colour::DARK_GREEN)
                        } else {
                            let credits = player.credits;
                            ("💰 Not Enough Credits", format!("Healing costs 50 credits. You have {}.", credits), serenity::Colour::RED)
                        }
                    } else {
                        ("Error", "Player not found.".to_string(), serenity::Colour::RED)
                    }
                };

                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed(result_title, &result_msg, result_color))
                            .components(vec![])
                    ),
                ).await?;
                break;
            }

            "sw_minigame" => {
                // MINIGAME
                let (name, desc, emojis, correct_emoji) = {
                    use rand::Rng;
                    let mut rng = rand::thread_rng();
                    
                    let minigames = vec![
                        ("Lightsaber Training", "Hit the training droid!", vec!["⬆️", "⬇️", "⬅️", "➡️"]),
                        ("Force Focus", "Concentrate on the Force!", vec!["🔵", "🔴", "🟢", "🟡"]),
                        ("Target Practice", "Deflect the blaster bolts!", vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"]),
                    ];

                    let selected = &minigames[rng.gen_range(0..minigames.len())];
                    let correct_index = rng.gen_range(0..selected.2.len());
                    let correct = selected.2[correct_index];
                    (selected.0.to_string(), selected.1.to_string(), selected.2.clone(), correct.to_string())
                };

                let buttons: Vec<_> = emojis.iter().enumerate().map(|(i, emoji)| {
                    serenity::CreateButton::new(format!("minigame_{}", i))
                        .label(emoji.to_string())
                        .style(serenity::ButtonStyle::Primary)
                }).collect();

                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed(
                                format!("🎮 Minigame: {}", name),
                                format!("{}\n\nQuickly click the correct symbol: **{}**\n\nYou have 10 seconds!", desc, correct_emoji),
                                serenity::Colour::DARK_TEAL,
                            ))
                            .components(vec![serenity::CreateActionRow::Buttons(buttons)])
                    ),
                ).await?;
            }

            action if action.starts_with("minigame_") => {
                // MINIGAME RESULT
                // Note: We can't verify the correct answer here without storing state
                // For simplicity, giving reduced XP
                let mut lock = ctx.data().saber_warriors.write().await;
                if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                    player.experience += 30; // Reduced since we can't verify
                    
                    let xp_needed = player.level * 200;
                    if player.experience >= xp_needed as u64 {
                        player.level += 1;
                        player.experience = 0;
                    }
                }
                drop(lock);
                ctx.data().save_saber_warriors().await?;

                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("Minigame Results", "✅ Completed! +30 XP", serenity::Colour::GOLD))
                            .components(vec![])
                    ),
                ).await?;
                break;
            }

            _ => {
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("Unknown Action", "This action is not recognized.", serenity::Colour::RED))
                            .components(vec![])
                    ),
                ).await?;
                break;
            }
        }
    }

    Ok(())
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors")]
async fn sw_duel(ctx: Context<'_>, opponent: serenity::User) -> Result<()> {
    let challenger = get_or_create_player(ctx).await?;
    
    if challenger.character.is_empty() {
        return reply_embed(ctx, "No Character", "Use `/sw_start` first!", serenity::Colour::RED).await;
    }

    if opponent.id == ctx.author().id {
        return reply_embed(ctx, "Invalid Opponent", "You can't duel yourself!", serenity::Colour::RED).await;
    }

    if opponent.bot {
        return reply_embed(ctx, "Invalid Opponent", "You can't duel bots!", serenity::Colour::RED).await;
    }

    // Get or create opponent player
    let opponent_player = {
        let user_id = opponent.id.get();
        let lock = ctx.data().saber_warriors.read().await;
        
        if !lock.players.contains_key(&user_id) {
            drop(lock);
            return reply_embed(
                ctx,
                "❌ Cannot Duel",
                format!("{} hasn't started playing yet! They need to use `/sw_start` first.", opponent.name),
                serenity::Colour::RED,
            ).await;
        }
        
        let opp = lock.players.get(&user_id).unwrap().clone();
        if opp.character.is_empty() {
            drop(lock);
            return reply_embed(
                ctx,
                "❌ Cannot Duel",
                format!("{} hasn't chosen a character yet!", opponent.name),
                serenity::Colour::RED,
            ).await;
        }
        opp
    };

    // Send duel request
    let embed = base_embed(
        "⚔️ Duel Challenge!",
        format!(
            "**{}** ({}) challenges **{}** ({}) to a lightsaber duel!\n\n\
             {} - Level {} | HP: {}\n\
             {} - Level {} | HP: {}\n\n\
             {} react with ✅ to accept or ❌ to decline!\n\n\
             You have 30 seconds to respond.",
            ctx.author().name,
            challenger.character,
            opponent.name,
            opponent_player.character,
            ctx.author().name,
            challenger.level,
            challenger.max_hp,
            opponent.name,
            opponent_player.level,
            opponent_player.max_hp,
            opponent.mention(),
        ),
        serenity::Colour::ORANGE,
    );

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    let mut msg = reply.message().await?.into_owned();

    msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode("✅".to_string())).await?;
    msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode("❌".to_string())).await?;

    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(opponent.id)
        .timeout(StdDuration::from_secs(30))
        .await;

    match reaction {
        Some(reaction) if reaction.emoji.to_string() == "✅" => {
            msg.delete_reactions(ctx.serenity_context()).await.ok();
            
            // Start the turn-based duel
            start_turn_based_duel(
                ctx,
                msg,
                ctx.author().clone(),
                opponent.clone(),
                challenger,
                opponent_player,
            ).await?;
        }
        Some(_) => {
            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed(
                    "❌ Duel Declined",
                    format!("{} declined the duel.", opponent.name),
                    serenity::Colour::RED,
                ))
            ).await?;
            msg.delete_reactions(ctx.serenity_context()).await.ok();
        }
        None => {
            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed(
                    "⏰ Duel Expired",
                    format!("{} didn't respond in time.", opponent.name),
                    serenity::Colour::DARK_GREY,
                ))
            ).await?;
            msg.delete_reactions(ctx.serenity_context()).await.ok();
        }
    }

    Ok(())
}

async fn start_turn_based_duel(
    ctx: Context<'_>,
    mut msg: serenity::Message,
    player1_user: serenity::User,
    player2_user: serenity::User,
    mut player1: SaberWarriorsPlayer,
    mut player2: SaberWarriorsPlayer,
) -> Result<()> {
    // Reset HP for both players
    player1.current_hp = player1.max_hp;
    player2.current_hp = player2.max_hp;

    let mut current_turn = 1; // 1 = player1, 2 = player2
    let mut round = 1;

    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
        .embed(base_embed(
            "⚔️ THE DUEL BEGINS!",
            format!(
                "**Round 1**\n\n\
                 {} ({})\nHP: {}/{}\nLevel: {}\n\n\
                 🆚\n\n\
                 {} ({})\nHP: {}/{}\nLevel: {}\n\n\
                 {} goes first!",
                player1_user.name,
                player1.character,
                player1.current_hp,
                player1.max_hp,
                player1.level,
                player2_user.name,
                player2.character,
                player2.current_hp,
                player2.max_hp,
                player2.level,
                player1_user.name,
            ),
            serenity::Colour::GOLD,
        ))
    ).await?;

    tokio::time::sleep(StdDuration::from_secs(2)).await;

    // Battle loop
    loop {
        let (attacker_user, defender_user, attacker, defender) = if current_turn == 1 {
            (&player1_user, &player2_user, &mut player1, &mut player2)
        } else {
            (&player2_user, &player1_user, &mut player2, &mut player1)
        };

        // Show attack options
        let mut attack_desc = format!(
            "**Round {} - {}'s Turn**\n\n\
             Choose your attack:\n\n",
            round, attacker_user.name
        );

        let abilities_list: Vec<String> = if attacker.abilities.len() > 0 {
            attacker.abilities.iter().take(4).cloned().collect()
        } else {
            vec!["Basic Attack".to_string()]
        };

        for (i, ability) in abilities_list.iter().enumerate() {
            attack_desc.push_str(&format!("{}️⃣ {}\n", i + 1, ability));
        }

        attack_desc.push_str(&format!(
            "\n**Current HP:**\n{}: {}/{}\n{}: {}/{}",
            attacker_user.name,
            attacker.current_hp,
            attacker.max_hp,
            defender_user.name,
            defender.current_hp,
            defender.max_hp
        ));

        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed("⚔️ Choose Your Attack", attack_desc, serenity::Colour::BLUE))
        ).await?;

        msg.delete_reactions(ctx.serenity_context()).await.ok();
        let emojis = vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"];
        for emoji in &emojis[..abilities_list.len().min(4)] {
            msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
        }

        let reaction = msg
            .await_reaction(ctx.serenity_context())
            .author_id(attacker_user.id)
            .timeout(StdDuration::from_secs(30))
            .await;

        let chosen_attack = if let Some(reaction) = reaction {
            let emoji_str = reaction.emoji.to_string();
            let choice = emojis.iter().position(|&e| e == emoji_str).unwrap_or(0);
            abilities_list.get(choice).cloned().unwrap_or_else(|| "Basic Attack".to_string())
        } else {
            // Timeout - random attack
            abilities_list[0].clone()
        };

        // Calculate damage
        let damage = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_damage = 15 + (attacker.level * 2);
            let random_factor = rng.gen_range(-5..=10);
            (base_damage as i32 + random_factor).max(10) as u32
        };

        defender.current_hp = defender.current_hp.saturating_sub(damage);

        // Show attack result
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                "💥 Attack!",
                format!(
                    "**{}** used **{}**!\n\n\
                     💥 Dealt **{}** damage to **{}**!\n\n\
                     **HP Remaining:**\n\
                     {}: {}/{}\n\
                     {}: {}/{}",
                    attacker_user.name,
                    chosen_attack,
                    damage,
                    defender_user.name,
                    attacker_user.name,
                    attacker.current_hp,
                    attacker.max_hp,
                    defender_user.name,
                    defender.current_hp,
                    defender.max_hp
                ),
                serenity::Colour::ORANGE,
            ))
        ).await?;

        tokio::time::sleep(StdDuration::from_secs(3)).await;

        // Check if defender is defeated
        if defender.current_hp == 0 {
            msg.delete_reactions(ctx.serenity_context()).await.ok();
            
            // Update stats
            let mut lock = ctx.data().saber_warriors.write().await;
            if let Some(winner) = lock.players.get_mut(&attacker_user.id.get()) {
                winner.wins += 1;
                winner.experience += 150;
                winner.credits += 300;
                winner.current_hp = winner.max_hp; // Restore HP
                
                let xp_needed = winner.level * 200;
                if winner.experience >= xp_needed as u64 {
                    winner.level += 1;
                    winner.max_hp = 100 + (winner.level * 5); // Increase max HP on level up
                    winner.experience = 0;
                }
            }
            if let Some(loser) = lock.players.get_mut(&defender_user.id.get()) {
                loser.losses += 1;
                loser.experience += 50;
                loser.current_hp = loser.max_hp; // Restore HP
                
                let xp_needed = loser.level * 200;
                if loser.experience >= xp_needed as u64 {
                    loser.level += 1;
                    loser.max_hp = 100 + (loser.level * 5);
                    loser.experience = 0;
                }
            }
            drop(lock);
            ctx.data().save_saber_warriors().await?;

            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed(
                    "🏆 DUEL COMPLETE!",
                    format!(
                        "**{} WINS!**\n\n\
                         {} defeated {} in {} rounds!\n\n\
                         **Rewards:**\n\
                         🏆 Winner: +150 XP, +300 Credits\n\
                         ⚔️ Participant: +50 XP\n\n\
                         Well fought!",
                        attacker_user.name,
                        attacker_user.name,
                        defender_user.name,
                        round
                    ),
                    serenity::Colour::GOLD,
                ))
            ).await?;
            
            break;
        }

        // Switch turns
        current_turn = if current_turn == 1 { 2 } else { 1 };
        if current_turn == 1 {
            round += 1;
        }
    }

    Ok(())
}

// Story mode NPC battle system with buttons
async fn start_npc_battle(
    ctx: Context<'_>,
    msg: &mut serenity::Message,
    mut player: SaberWarriorsPlayer,
    mut opponent: NPCOpponent,
    rewards: ChapterRewards,
) -> Result<bool> {
    // Reset player HP
    player.current_hp = player.max_hp;
    let original_opponent_hp = opponent.hp;
    
    let mut round = 1;

    msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
        .embed(base_embed(
            "⚔️ BATTLE BEGINS!",
            format!(
                "**{} ({})**\nHP: {}/{}\nLevel: {}\n\n\
                 🆚\n\n\
                 **{}**\nHP: {}/{}\nLevel: {}\n\n{}",
                ctx.author().name,
                player.character,
                player.current_hp,
                player.max_hp,
                player.level,
                opponent.name,
                opponent.hp,
                original_opponent_hp,
                opponent.level,
                if opponent.is_boss { "⚠️ BOSS FIGHT!" } else { "Let the battle begin!" }
            ),
            if opponent.is_boss { serenity::Colour::DARK_RED } else { serenity::Colour::GOLD },
        ))
        .components(vec![])
    ).await?;

    tokio::time::sleep(StdDuration::from_secs(2)).await;

    // Battle loop
    loop {
        // Player's turn - show attack buttons
        let abilities_list: Vec<String> = if !player.abilities.is_empty() {
            player.abilities.iter().take(4).cloned().collect()
        } else {
            vec!["Basic Attack".to_string(), "Force Push".to_string(), "Defensive Stance".to_string()]
        };

        let attack_desc = format!(
            "**Round {} - Your Turn**\n\n\
             Choose your attack:\n\n\
             **Current HP:**\n\
             {}: {}/{}\n\
             {}: {}/{}",
            round,
            ctx.author().name,
            player.current_hp,
            player.max_hp,
            opponent.name,
            opponent.hp,
            original_opponent_hp
        );

        // Create attack buttons
        let attack_buttons: Vec<_> = abilities_list.iter().enumerate().map(|(i, ability)| {
            serenity::CreateButton::new(format!("attack_{}", i))
                .label(ability)
                .style(serenity::ButtonStyle::Primary)
        }).collect();

        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed("⚔️ Choose Your Attack", attack_desc, serenity::Colour::BLUE))
            .components(vec![serenity::CreateActionRow::Buttons(attack_buttons)])
        ).await?;

        // Wait for player attack choice
        let chosen_attack = if let Some(interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
            .author_id(ctx.author().id)
            .channel_id(ctx.channel_id())
            .timeout(StdDuration::from_secs(30))
            .filter(move |i| i.data.custom_id.starts_with("attack_"))
            .await
        {
            let choice_str = interaction.data.custom_id.strip_prefix("attack_").unwrap_or("0");
            let choice: usize = choice_str.parse().unwrap_or(0);
            interaction.defer(ctx.serenity_context()).await.ok();
            abilities_list.get(choice).cloned().unwrap_or_else(|| "Basic Attack".to_string())
        } else {
            // Timeout - use first attack
            abilities_list[0].clone()
        };

        // Calculate player damage
        let damage = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_damage = 15 + (player.level * 2);
            let random_factor = rng.gen_range(-5..=10);
            (base_damage as i32 + random_factor).max(10) as u32
        };

        opponent.hp = opponent.hp.saturating_sub(damage);

        // Show player attack result
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                "💥 Your Attack!",
                format!(
                    "You used **{}**!\n\n\
                     💥 Dealt **{}** damage to **{}**!\n\n\
                     **HP Remaining:**\n\
                     You: {}/{}\n\
                     {}: {}/{}",
                    chosen_attack,
                    damage,
                    opponent.name,
                    player.current_hp,
                    player.max_hp,
                    opponent.name,
                    opponent.hp,
                    original_opponent_hp
                ),
                serenity::Colour::ORANGE,
            ))
            .components(vec![])
        ).await?;

        tokio::time::sleep(StdDuration::from_secs(2)).await;

        // Check if opponent is defeated
        if opponent.hp == 0 {
            // Player wins!
            let mut lock = ctx.data().saber_warriors.write().await;
            if let Some(winner) = lock.players.get_mut(&ctx.author().id.get()) {
                winner.experience += rewards.xp;
                winner.credits += rewards.credits;
                winner.current_hp = winner.max_hp; // Restore HP
                
                let xp_needed = winner.level * 200;
                let mut leveled_up = false;
                while winner.experience >= xp_needed as u64 {
                    winner.level += 1;
                    winner.max_hp = 100 + (winner.level * 5);
                    winner.experience -= xp_needed as u64;
                    leveled_up = true;
                }
                
                let level_text = if leveled_up {
                    format!("\n🎉 **LEVEL UP!** You are now Level {}!", winner.level)
                } else {
                    String::new()
                };
                
                drop(lock);
                ctx.data().save_saber_warriors().await?;

                msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                    .embed(base_embed(
                        "🏆 VICTORY!",
                        format!(
                            "**You defeated {}!**\n\n\
                             **Rewards:**\n\
                             ✨ +{} XP\n\
                             💰 +{} Credits{}{}",
                            opponent.name,
                            rewards.xp,
                            rewards.credits,
                            level_text,
                            if opponent.is_boss { "\n\n⭐ **BOSS DEFEATED!**" } else { "" }
                        ),
                        serenity::Colour::GOLD,
                    ))
                    .components(vec![])
                ).await?;
            }
            
            return Ok(true); // Player won
        }

        // NPC's turn
        let npc_ability = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let idx = rng.gen_range(0..opponent.abilities.len());
            opponent.abilities[idx].clone()
        };

        let npc_damage = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_damage = 12 + (opponent.level * 2);
            let random_factor = rng.gen_range(-3..=8);
            (base_damage as i32 + random_factor).max(8) as u32
        };

        player.current_hp = player.current_hp.saturating_sub(npc_damage);

        // Show NPC attack
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                "💢 Enemy Attack!",
                format!(
                    "**{}** used **{}**!\n\n\
                     💥 Dealt **{}** damage to you!\n\n\
                     **HP Remaining:**\n\
                     You: {}/{}\n\
                     {}: {}/{}",
                    opponent.name,
                    npc_ability,
                    npc_damage,
                    player.current_hp,
                    player.max_hp,
                    opponent.name,
                    opponent.hp,
                    original_opponent_hp
                ),
                serenity::Colour::RED,
            ))
            .components(vec![])
        ).await?;

        tokio::time::sleep(StdDuration::from_secs(2)).await;

        // Check if player is defeated
        if player.current_hp == 0 {
            msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
                .embed(base_embed(
                    "💀 DEFEAT",
                    format!(
                        "You were defeated by **{}**...\n\n\
                         Try again when you're stronger!",
                        opponent.name
                    ),
                    serenity::Colour::DARK_GREY,
                ))
                .components(vec![])
            ).await?;
            
            // Restore player HP
            let mut lock = ctx.data().saber_warriors.write().await;
            if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                player.current_hp = player.max_hp;
            }
            drop(lock);
            ctx.data().save_saber_warriors().await?;
            
            return Ok(false); // Player lost
        }

        round += 1;
    }
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors")]
async fn sw_shop(ctx: Context<'_>) -> Result<()> {
    let player = get_or_create_player(ctx).await?;
    
    if player.character.is_empty() {
        return reply_embed(ctx, "No Character", "Use `/sw_start` first!", serenity::Colour::RED).await;
    }

    let unlockables = get_unlockable_characters();
    let mut description = format!("**Your Credits:** {} 💰\n\n**Available Characters:**\n\n", player.credits);
    
    for (i, (name, abilities, desc, cost)) in unlockables.iter().enumerate() {
        let owned = player.unlocked_characters.contains(&name.to_string());
        let status = if owned { "✅ Owned".to_string() } else { format!("💰 {} credits", cost) };
        description.push_str(&format!("**{}. {}** ({}) - {}\nAbilities: {}\n\n", i + 1, name, status, desc, abilities));
    }

    let embed = base_embed("🛒 Character Shop", description, serenity::Colour::GOLD);
    
    // Create buttons for character purchase (max 5 per row)
    let buttons1: Vec<_> = unlockables.iter().take(4).enumerate().map(|(i, (name, _, _, cost))| {
        let is_owned = player.unlocked_characters.contains(&name.to_string());
        serenity::CreateButton::new(format!("shop_{}", i))
            .label(if is_owned { 
                format!("{} ✅", name) 
            } else { 
                format!("{} ({})", name, cost) 
            })
            .style(if is_owned { 
                serenity::ButtonStyle::Secondary 
            } else { 
                serenity::ButtonStyle::Success 
            })
            .disabled(is_owned)
    }).collect();
    
    let buttons2: Vec<_> = unlockables.iter().skip(4).enumerate().map(|(i, (name, _, _, cost))| {
        let is_owned = player.unlocked_characters.contains(&name.to_string());
        serenity::CreateButton::new(format!("shop_{}", i + 4))
            .label(if is_owned { 
                format!("{} ✅", name) 
            } else { 
                format!("{} ({})", name, cost) 
            })
            .style(if is_owned { 
                serenity::ButtonStyle::Secondary 
            } else { 
                serenity::ButtonStyle::Success 
            })
            .disabled(is_owned)
    }).collect();
    
    let mut components = vec![serenity::CreateActionRow::Buttons(buttons1)];
    if !buttons2.is_empty() {
        components.push(serenity::CreateActionRow::Buttons(buttons2));
    }

    ctx.send(
        poise::CreateReply::default()
            .embed(embed)
            .components(components)
    ).await?;

    // Wait for button interaction
    if let Some(interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
        .author_id(ctx.author().id)
        .channel_id(ctx.channel_id())
        .timeout(StdDuration::from_secs(60))
        .filter(move |i| i.data.custom_id.starts_with("shop_"))
        .await
    {
        let choice_str = interaction.data.custom_id.strip_prefix("shop_").unwrap_or("0");
        let index: usize = choice_str.parse().unwrap_or(0);

        if index < unlockables.len() {
            let (name, abilities, _, cost) = unlockables[index];
            
            // Check if already owned
            {
                let lock = ctx.data().saber_warriors.read().await;
                if let Some(player) = lock.players.get(&ctx.author().id.get()) {
                    if player.unlocked_characters.contains(&name.to_string()) {
                        drop(lock);
                        interaction.create_response(
                            ctx.serenity_context(),
                            serenity::CreateInteractionResponse::UpdateMessage(
                                serenity::CreateInteractionResponseMessage::new()
                                    .embed(base_embed("Already Owned", format!("You already own {}!", name), serenity::Colour::ORANGE))
                                    .components(vec![])
                            ),
                        ).await?;
                        return Ok(());
                    }
                }
            }
            
            // Try to purchase
            let (success, message, color) = {
                let mut lock = ctx.data().saber_warriors.write().await;
                if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                    if player.credits >= cost as u64 {
                        player.credits -= cost as u64;
                        player.unlocked_characters.push(name.to_string());
                        player.character = name.to_string();
                        player.abilities = abilities.split(", ").map(|s| s.to_string()).collect();
                        let remaining = player.credits;
                        (true, format!("You purchased and equipped **{}**!\n\nNew abilities: {}\nRemaining credits: {}", name, abilities, remaining), serenity::Colour::GOLD)
                    } else {
                        let current = player.credits;
                        (false, format!("You need {} credits but only have {}.", cost, current), serenity::Colour::RED)
                    }
                } else {
                    (false, "Player not found.".to_string(), serenity::Colour::RED)
                }
            };
            
            if success {
                ctx.data().save_saber_warriors().await?;
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("✅ Character Unlocked!", message, color))
                            .components(vec![])
                    ),
                ).await?;
            } else {
                interaction.create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::UpdateMessage(
                        serenity::CreateInteractionResponseMessage::new()
                            .embed(base_embed("💰 Not Enough Credits", message, color))
                            .components(vec![])
                    ),
                ).await?;
            }
        }
    }

    Ok(())
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors")]
async fn sw_switch(ctx: Context<'_>) -> Result<()> {
    let player = get_or_create_player(ctx).await?;
    
    if player.character.is_empty() {
        return reply_embed(ctx, "No Character", "Use `/sw_start` first!", serenity::Colour::RED).await;
    }

    if player.unlocked_characters.len() <= 1 {
        return reply_embed(
            ctx,
            "No Other Characters",
            "You only have one character unlocked! Purchase more from `/sw_shop` to switch between them.",
            serenity::Colour::ORANGE,
        ).await;
    }

    // Build character list with their abilities
    let mut description = format!("**Current Character:** {}\n\nSelect a character to switch to:\n\n", player.character);
    
    // Get all character data
    let all_chars = {
        let mut chars = Vec::new();
        for (name, abilities, desc) in get_starter_characters() {
            chars.push((name, abilities, desc));
        }
        for (name, abilities, desc, _) in get_unlockable_characters() {
            chars.push((name, abilities, desc));
        }
        // Add Darth Revan
        chars.push(("Darth Revan", "⚫ Force Storm, ⚡ Force Lightning, 🌌 Force Drain, ⚔️ Lightsaber Mastery, 🔮 Battle Meditation", "Legendary Sith Lord"));
        chars
    };

    let mut available_chars = Vec::new();
    for (i, unlocked_name) in player.unlocked_characters.iter().enumerate() {
        if let Some((name, abilities, desc)) = all_chars.iter().find(|(n, _, _)| n == unlocked_name) {
            let current_marker = if unlocked_name == &player.character { " ✅" } else { "" };
            description.push_str(&format!("**{}. {}**{}\n{}\nAbilities: {}\n\n", i + 1, name, current_marker, desc, abilities));
            available_chars.push((name, abilities));
        }
    }

    if available_chars.is_empty() {
        return reply_embed(ctx, "Error", "No characters available to switch to.", serenity::Colour::RED).await;
    }

    let embed = base_embed("🔄 Switch Character", description, serenity::Colour::BLUE);
    
    // Create buttons for character switching (max 5 per row, max 5 rows)
    let mut components = Vec::new();
    for chunk in available_chars.chunks(5) {
        let buttons: Vec<_> = chunk.iter().enumerate().map(|(idx, (name, _))| {
            let global_idx = components.len() * 5 + idx;
            let name_str = (*name).to_string();
            serenity::CreateButton::new(format!("switch_{}", global_idx))
                .label(name_str.clone())
                .style(if player.character == name_str {
                    serenity::ButtonStyle::Success
                } else {
                    serenity::ButtonStyle::Primary
                })
        }).collect();
        components.push(serenity::CreateActionRow::Buttons(buttons));
        if components.len() >= 5 {
            break;
        }
    }

    ctx.send(
        poise::CreateReply::default()
            .embed(embed)
            .components(components)
    ).await?;

    // Wait for button interaction
    if let Some(interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
        .author_id(ctx.author().id)
        .channel_id(ctx.channel_id())
        .timeout(StdDuration::from_secs(30))
        .filter(move |i| i.data.custom_id.starts_with("switch_"))
        .await
    {
        let choice_str = interaction.data.custom_id.strip_prefix("switch_").unwrap_or("0");
        let index: usize = choice_str.parse().unwrap_or(0);

        if index < available_chars.len() {
            let (name, abilities) = available_chars[index];
            let ability_list: Vec<String> = abilities.split(", ").map(|s| s.to_string()).collect();

            let mut lock = ctx.data().saber_warriors.write().await;
            if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
                player.character = name.to_string();
                player.abilities = ability_list;
            }
            drop(lock);
            ctx.data().save_saber_warriors().await?;

            interaction.create_response(
                ctx.serenity_context(),
                serenity::CreateInteractionResponse::UpdateMessage(
                    serenity::CreateInteractionResponseMessage::new()
                        .embed(base_embed(
                            "✅ Character Switched!",
                            format!(
                                "You are now playing as **{}**!\n\nAbilities: {}\n\nUse `/sw_profile` to view your stats.",
                                name, abilities
                            ),
                            serenity::Colour::FOOYOO,
                        ))
                        .components(vec![])
                ),
            ).await?;
        }
    }

    Ok(())
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors")]
async fn sw_heal(ctx: Context<'_>) -> Result<()> {
    let player = get_or_create_player(ctx).await?;
    
    if player.character.is_empty() {
        return reply_embed(ctx, "No Character", "Use `/sw_start` first!", serenity::Colour::RED).await;
    }

    if player.current_hp == player.max_hp {
        return reply_embed(
            ctx,
            "❤️ Already at Full HP",
            format!("Your HP is already at maximum: {}/{}", player.max_hp, player.max_hp),
            serenity::Colour::FOOYOO,
        ).await;
    }

    let heal_cost = 50;
    
    if player.credits < heal_cost {
        return reply_embed(
            ctx,
            "💰 Not Enough Credits",
            format!("Healing costs {} credits. You only have {}.", heal_cost, player.credits),
            serenity::Colour::RED,
        ).await;
    }

    let mut lock = ctx.data().saber_warriors.write().await;
    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
        player.credits -= heal_cost;
        player.current_hp = player.max_hp;
    }
    drop(lock);
    ctx.data().save_saber_warriors().await?;

    reply_embed(
        ctx,
        "❤️ HP Restored!",
        format!(
            "You used a healing station on {}.\n\n\
             HP restored to {}/{}!\n\
             Credits remaining: {}",
            player.current_planet,
            player.max_hp,
            player.max_hp,
            player.credits - heal_cost
        ),
        serenity::Colour::FOOYOO,
    ).await
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors")]
async fn sw_quest(ctx: Context<'_>) -> Result<()> {
    let player = get_or_create_player(ctx).await?;
    
    if player.character.is_empty() {
        return reply_embed(ctx, "No Character", "Use `/sw_start` first!", serenity::Colour::RED).await;
    }

    // Check cooldown (30 minutes)
    let current_time = chrono::Utc::now().timestamp() as u64;
    let cooldown_seconds = 1800; // 30 minutes
    
    if current_time - player.last_quest_time < cooldown_seconds {
        let time_left = cooldown_seconds - (current_time - player.last_quest_time);
        let minutes_left = time_left / 60;
        let seconds_left = time_left % 60;
        
        return reply_embed(
            ctx,
            "⏰ Quest Cooldown Active",
            format!(
                "You need to rest before taking another quest!\n\n\
                 Time remaining: **{} minutes, {} seconds**\n\n\
                 Quests are challenging - use this time to duel, explore, or play minigames!",
                minutes_left, seconds_left
            ),
            serenity::Colour::ORANGE,
        ).await;
    }

    // Update last quest time
    {
        let mut lock = ctx.data().saber_warriors.write().await;
        if let Some(p) = lock.players.get_mut(&ctx.author().id.get()) {
            p.last_quest_time = current_time;
        }
        drop(lock);
        ctx.data().save_saber_warriors().await?;
    }

    // Select quest type
    let quest_type = {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        rng.gen_range(0..5)
    };

    match quest_type {
        0 => bounty_hunt_quest(ctx, player).await,
        1 => rescue_mission_quest(ctx, player).await,
        2 => artifact_recovery_quest(ctx, player).await,
        3 => diplomatic_mission_quest(ctx, player).await,
        4 => combat_trial_quest(ctx, player).await,
        _ => bounty_hunt_quest(ctx, player).await,
    }
}

#[allow(dead_code)]
async fn bounty_hunt_quest(ctx: Context<'_>, player: SaberWarriorsPlayer) -> Result<()> {
    let embed = base_embed(
        "🎯 Bounty Hunt Quest",
        format!(
            "A dangerous bounty has appeared on {}!\n\n\
             **Target:** Cad Bane, a notorious bounty hunter\n\
             **Difficulty:** ⭐⭐⭐\n\
             **Rewards:** 350 XP, 200 Credits\n\n\
             You've tracked Cad Bane to a cantina. How do you approach?\n\n\
             1️⃣ **Confront Directly** - Challenge him openly (High risk, high reward)\n\
             2️⃣ **Stealth Capture** - Sneak up from behind (Moderate risk)\n\
             3️⃣ **Set a Trap** - Use the environment (Low risk, requires intelligence)\n\
             4️⃣ **Negotiate** - Try to reason with him (Very risky)",
            player.current_planet
        ),
        serenity::Colour::ORANGE,
    );

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    let mut msg = reply.message().await?.into_owned();

    let emojis = vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"];
    for emoji in &emojis {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }

    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(45))
        .await;

    if let Some(reaction) = reaction {
        let emoji_str = reaction.emoji.to_string();
        let choice = emojis.iter().position(|&e| e == emoji_str).unwrap_or(0);

        let (success, narrative, xp, credits) = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_chance = 30.0 + (player.level as f32 * 2.5);
            
            match choice {
                0 => { // Direct confrontation
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 10.0 {
                        (true, "💥 You engage Cad Bane in an intense blaster duel! Your lightsaber deflects his shots, and you disarm him with a swift Force push. Bounty captured!", 350, 200)
                    } else {
                        (false, "💨 Cad Bane was ready for a direct fight! He uses smoke grenades to escape while you're blinded. You gain combat experience but lose the bounty.", 100, 0)
                    }
                }
                1 => { // Stealth
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 20.0 {
                        (true, "🥷 You silently approach through the shadows. Before Cad Bane can react, you use the Force to disable his weapons. Clean capture!", 350, 200)
                    } else {
                        (false, "👂 Your footstep alerts Cad Bane! He spins and fires, forcing you into cover. He escapes through a back exit during the chaos.", 100, 0)
                    }
                }
                2 => { // Set trap
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 30.0 {
                        (true, "🎯 You rig the cantina's energy cell to overload when he moves. The distraction works perfectly, and you capture him easily! Smart thinking!", 350, 200)
                    } else {
                        (false, "⚠️ Cad Bane notices the trap wires! He shoots them out and calls you an amateur before escaping through the ceiling.", 80, 0)
                    }
                }
                3 => { // Negotiate
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance - 20.0 { // Very difficult
                        (true, "🤝 Amazingly, you convince Cad Bane that turning himself in will earn him more respect. He agrees! Legendary negotiation!", 400, 250)
                    } else {
                        (false, "😂 Cad Bane laughs at your attempt to reason with him. 'Nice try, kid,' he says before stunning you with a shock grenade and escaping.", 50, 0)
                    }
                }
                _ => (false, "Time ran out!", 0, 0)
            }
        };

        msg.delete_reactions(ctx.serenity_context()).await.ok();

        // Update player stats
        let mut lock = ctx.data().saber_warriors.write().await;
        if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
            player.experience += xp;
            player.credits += credits;
            if success {
                player.quests_completed += 1;
            }
            
            let xp_needed = player.level * 200;
            if player.experience >= xp_needed as u64 {
                player.level += 1;
                player.max_hp = 100 + (player.level * 5);
                player.experience = 0;
            }
        }
        drop(lock);
        ctx.data().save_saber_warriors().await?;

        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                if success { "✅ Quest Complete!" } else { "❌ Quest Failed" },
                format!("{}\n\n**Rewards:**\n• {} XP\n• {} Credits", narrative, xp, credits),
                if success { serenity::Colour::GOLD } else { serenity::Colour::ORANGE },
            ))
        ).await?;
    } else {
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed("⏰ Quest Expired", "You took too long and Cad Bane escaped!", serenity::Colour::DARK_GREY))
        ).await?;
    }

    Ok(())
}

#[allow(dead_code)]
async fn rescue_mission_quest(ctx: Context<'_>, player: SaberWarriorsPlayer) -> Result<()> {
    let embed = base_embed(
        "🆘 Rescue Mission Quest",
        "Pirates have taken hostages on a cargo ship!\n\n\
         **Objective:** Rescue 5 hostages from space pirates\n\
         **Difficulty:** ⭐⭐⭐⭐\n\
         **Rewards:** 400 XP, 180 Credits\n\n\
         You board the ship. The pirates haven't noticed you yet.\n\n\
         1️⃣ **Disable Power** - Cut ship power, rescue in darkness\n\
         2️⃣ **Create Distraction** - Trigger alarms to draw pirates away\n\
         3️⃣ **Direct Assault** - Fight your way to the hostages\n\
         4️⃣ **Mind Trick** - Use the Force to confuse the guards",
        serenity::Colour::RED,
    );

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    let mut msg = reply.message().await?.into_owned();

    let emojis = vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"];
    for emoji in &emojis {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }

    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(45))
        .await;

    if let Some(reaction) = reaction {
        let emoji_str = reaction.emoji.to_string();
        let choice = emojis.iter().position(|&e| e == emoji_str).unwrap_or(0);

        let (success, narrative, xp, credits, hostages_saved) = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_chance = 25.0 + (player.level as f32 * 2.5);
            
            match choice {
                0 => { // Disable power
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 25.0 {
                        (true, "💡 You cut the main power! In the chaos and darkness, you use the Force to sense the hostages and lead all 5 to safety. Perfect execution!", 400, 180, 5)
                    } else {
                        (false, "⚡ You trip a backup generator! The lights come back on, alerting the pirates. You save 2 hostages before being forced to retreat.", 150, 60, 2)
                    }
                }
                1 => { // Distraction
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 15.0 {
                        (true, "🚨 Your distraction works! Pirates rush to the alarm, and you quietly evacuate all hostages through the escape pods. Mission success!", 400, 180, 5)
                    } else {
                        (false, "📢 Only half the pirates fall for the distraction! You save 3 hostages but the others are moved to a more secure location.", 200, 90, 3)
                    }
                }
                2 => { // Direct assault
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance {
                        (true, "⚔️ You charge in, lightsaber blazing! The pirates are overwhelmed by your combat prowess. All hostages rescued safely!", 400, 180, 5)
                    } else {
                        (false, "💥 The pirates put up fierce resistance! You defeat them but 2 hostages are injured in the crossfire. You save 3.", 180, 70, 3)
                    }
                }
                3 => { // Mind trick
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 20.0 {
                        (true, "🧠 'These aren't the hostages you're looking for.' The guards walk away confused, and you free everyone without violence! Masterful!", 450, 200, 5)
                    } else {
                        (false, "😵 Your mind trick works on some guards but the captain is resistant! You free 4 hostages but one is still held.", 250, 100, 4)
                    }
                }
                _ => (false, "Time ran out!", 0, 0, 0)
            }
        };

        msg.delete_reactions(ctx.serenity_context()).await.ok();

        let mut lock = ctx.data().saber_warriors.write().await;
        if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
            player.experience += xp;
            player.credits += credits;
            if success {
                player.quests_completed += 1;
            }
            
            let xp_needed = player.level * 200;
            if player.experience >= xp_needed as u64 {
                player.level += 1;
                player.max_hp = 100 + (player.level * 5);
                player.experience = 0;
            }
        }
        drop(lock);
        ctx.data().save_saber_warriors().await?;

        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                if success { "✅ Mission Success!" } else { "⚠️ Partial Success" },
                format!("{}\n\n**Hostages Saved:** {}/5\n**Rewards:**\n• {} XP\n• {} Credits", narrative, hostages_saved, xp, credits),
                if success { serenity::Colour::GOLD } else { serenity::Colour::ORANGE },
            ))
        ).await?;
    } else {
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed("⏰ Mission Failed", "The pirates escaped with the hostages!", serenity::Colour::DARK_GREY))
        ).await?;
    }

    Ok(())
}

#[allow(dead_code)]
async fn artifact_recovery_quest(ctx: Context<'_>, player: SaberWarriorsPlayer) -> Result<()> {
    let embed = base_embed(
        "🏺 Ancient Artifact Quest",
        "A lost Jedi Holocron has been detected in ancient ruins!\n\n\
         **Objective:** Recover the Holocron from the Temple of Shadows\n\
         **Difficulty:** ⭐⭐⭐⭐⭐\n\
         **Rewards:** 500 XP, 250 Credits, Rare Artifact\n\n\
         You enter the temple and face THREE TRIALS:\n\n\
         1️⃣ **Trial of Strength** - Break through the stone barrier\n\
         2️⃣ **Trial of Wisdom** - Solve the ancient puzzle\n\
         3️⃣ **Trial of Spirit** - Meditate and commune with the Force\n\
         4️⃣ **Trial of Balance** - Navigate the light and dark paths",
        serenity::Colour::DARK_PURPLE,
    );

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    let mut msg = reply.message().await?.into_owned();

    let emojis = vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"];
    for emoji in &emojis {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }

    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(45))
        .await;

    if let Some(reaction) = reaction {
        let emoji_str = reaction.emoji.to_string();
        let choice = emojis.iter().position(|&e| e == emoji_str).unwrap_or(0);

        let (success, narrative, xp, credits, bonus) = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_chance = 20.0 + (player.level as f32 * 3.0);
            
            match choice {
                0 => { // Strength
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance {
                        (true, "💪 You channel the Force into your body! With a mighty strike, the barrier shatters. The Holocron is yours! The temple recognizes your power.", 500, 250, " + New Ability Unlocked!")
                    } else {
                        (false, "🪨 The barrier is too strong! You exhaust yourself trying to break it. The temple collapses around you as you flee empty-handed.", 120, 50, "")
                    }
                }
                1 => { // Wisdom
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 20.0 {
                        (true, "🧩 You study the ancient symbols and solve the puzzle elegantly! The Holocron appears as a reward. The Force flows through you with new understanding.", 550, 280, " + Wisdom Bonus!")
                    } else {
                        (false, "❌ The puzzle is beyond your current knowledge. You trigger a trap mechanism but escape with ancient texts. Partial knowledge gained.", 180, 80, "")
                    }
                }
                2 => { // Spirit
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 15.0 {
                        (true, "🧘 You enter deep meditation. The spirits of ancient Jedi appear and test your resolve. Finding you worthy, they guide you to the Holocron!", 520, 260, " + Force Spirit Connection!")
                    } else {
                        (false, "👻 Dark visions cloud your meditation! You break contact before being consumed. You feel the Holocron's presence but cannot reach it.", 150, 70, "")
                    }
                }
                3 => { // Balance
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 10.0 {
                        (true, "⚖️ You walk the razor's edge between light and dark! The temple tests both sides of the Force. You pass with perfect balance and claim the Holocron!", 600, 300, " + Force Balance Achievement!")
                    } else {
                        (false, "🌓 You lean too far toward one side! The temple's defenses activate. You're forced to retreat but gain insight into both paths of the Force.", 200, 100, "")
                    }
                }
                _ => (false, "Time ran out!", 0, 0, "")
            }
        };

        msg.delete_reactions(ctx.serenity_context()).await.ok();

        let mut lock = ctx.data().saber_warriors.write().await;
        if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
            player.experience += xp;
            player.credits += credits;
            if success {
                player.quests_completed += 1;
            }
            
            let xp_needed = player.level * 200;
            if player.experience >= xp_needed as u64 {
                player.level += 1;
                player.max_hp = 100 + (player.level * 5);
                player.experience = 0;
            }
        }
        drop(lock);
        ctx.data().save_saber_warriors().await?;

        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                if success { "🏆 Trial Complete!" } else { "💫 Trial Failed" },
                format!("{}\n\n**Rewards:**\n• {} XP\n• {} Credits{}", narrative, xp, credits, bonus),
                if success { serenity::Colour::GOLD } else { serenity::Colour::ORANGE },
            ))
        ).await?;
    } else {
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed("⏰ Temple Sealed", "The temple's defenses activate. You must retreat!", serenity::Colour::DARK_GREY))
        ).await?;
    }

    Ok(())
}

#[allow(dead_code)]
async fn diplomatic_mission_quest(ctx: Context<'_>, player: SaberWarriorsPlayer) -> Result<()> {
    let embed = base_embed(
        "🤝 Diplomatic Mission Quest",
        "Two warring factions need a mediator!\n\n\
         **Objective:** Broker peace between rival clans\n\
         **Difficulty:** ⭐⭐⭐\n\
         **Rewards:** 350 XP, 220 Credits\n\n\
         Both sides are angry. How do you proceed?\n\n\
         1️⃣ **Appeal to Logic** - Present facts and benefits of peace\n\
         2️⃣ **Appeal to Emotion** - Remind them of shared history\n\
         3️⃣ **Show Force** - Demonstrate power to intimidate both sides\n\
         4️⃣ **Find Compromise** - Craft a creative middle-ground solution",
        serenity::Colour::BLUE,
    );

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    let mut msg = reply.message().await?.into_owned();

    let emojis = vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"];
    for emoji in &emojis {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }

    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(45))
        .await;

    if let Some(reaction) = reaction {
        let emoji_str = reaction.emoji.to_string();
        let choice = emojis.iter().position(|&e| e == emoji_str).unwrap_or(0);

        let (success, narrative, xp, credits) = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_chance = 35.0 + (player.level as f32 * 2.5);
            
            match choice {
                0 => { // Logic
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 15.0 {
                        (true, "📊 You present detailed economic analyses showing mutual benefits. Both leaders see reason and agree to a trade alliance! Diplomatic victory!", 350, 220)
                    } else {
                        (false, "📉 They're too emotional to hear logic right now. Your facts are dismissed as 'propaganda.' Negotiations break down.", 100, 50)
                    }
                }
                1 => { // Emotion
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 25.0 {
                        (true, "❤️ You tell stories of when both clans fought together against a common threat. Tears flow as old friendships are remembered. Peace treaty signed!", 380, 240)
                    } else {
                        (false, "💔 Old wounds run too deep. Your attempts to recall the past only remind them of betrayals. The meeting ends in shouting.", 90, 40)
                    }
                }
                2 => { // Show force
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance - 10.0 {
                        (true, "⚡ You unleash a display of Force power that leaves both sides awed. 'Fight each other, or unite under my guidance,' you say. They choose unity!", 400, 250)
                    } else {
                        (false, "😠 Your show of force offends both sides! They see you as a bully and unite... against YOU. You have to flee the negotiations.", 70, 30)
                    }
                }
                3 => { // Compromise
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 20.0 {
                        (true, "🎯 You propose a rotating leadership council and shared resources. Both sides love the creative solution! A new era of cooperation begins!", 420, 260)
                    } else {
                        (false, "🤔 Your compromise solution is too complex and satisfies neither side. They reject it and storm out. Back to square one.", 110, 60)
                    }
                }
                _ => (false, "Time ran out!", 0, 0)
            }
        };

        msg.delete_reactions(ctx.serenity_context()).await.ok();

        let mut lock = ctx.data().saber_warriors.write().await;
        if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
            player.experience += xp;
            player.credits += credits;
            if success {
                player.quests_completed += 1;
            }
            
            let xp_needed = player.level * 200;
            if player.experience >= xp_needed as u64 {
                player.level += 1;
                player.max_hp = 100 + (player.level * 5);
                player.experience = 0;
            }
        }
        drop(lock);
        ctx.data().save_saber_warriors().await?;

        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                if success { "🕊️ Peace Achieved!" } else { "⚔️ Negotiations Failed" },
                format!("{}\n\n**Rewards:**\n• {} XP\n• {} Credits", narrative, xp, credits),
                if success { serenity::Colour::GOLD } else { serenity::Colour::ORANGE },
            ))
        ).await?;
    } else {
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed("⏰ Time Expired", "Both factions left the negotiation table.", serenity::Colour::DARK_GREY))
        ).await?;
    }

    Ok(())
}

#[allow(dead_code)]
async fn combat_trial_quest(ctx: Context<'_>, player: SaberWarriorsPlayer) -> Result<()> {
    let embed = base_embed(
        "⚔️ Combat Trial Quest",
        "Challenge the Arena Champion for glory!\n\n\
         **Objective:** Defeat the mysterious Arena Master\n\
         **Difficulty:** ⭐⭐⭐⭐⭐\n\
         **Rewards:** 450 XP, 300 Credits, Honor\n\n\
         The Arena Master appears wielding dual lightsabers!\n\n\
         Choose your combat form:\n\n\
         1️⃣ **Form I - Shii-Cho** - Aggressive, unpredictable strikes\n\
         2️⃣ **Form III - Soresu** - Defensive, wait for opening\n\
         3️⃣ **Form V - Djem So** - Counter-attack focused\n\
         4️⃣ **Form VII - Juyo** - Channel rage for power (Risky!)",
        serenity::Colour::DARK_RED,
    );

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    let mut msg = reply.message().await?.into_owned();

    let emojis = vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"];
    for emoji in &emojis {
        msg.react(ctx.serenity_context(), serenity::ReactionType::Unicode(emoji.to_string())).await?;
    }

    let reaction = msg
        .await_reaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(StdDuration::from_secs(45))
        .await;

    if let Some(reaction) = reaction {
        let emoji_str = reaction.emoji.to_string();
        let choice = emojis.iter().position(|&e| e == emoji_str).unwrap_or(0);

        let (success, narrative, xp, credits) = {
            use rand::Rng;
            let mut rng = rand::thread_rng();
            let base_chance = 20.0 + (player.level as f32 * 3.0);
            
            match choice {
                0 => { // Form I
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 10.0 {
                        (true, "💥 Your wild, unpredictable attacks confuse the Arena Master! He can't follow your erratic pattern. You land a decisive strike and win!", 450, 300)
                    } else {
                        (false, "🌀 The Arena Master reads your pattern! He parries every strike and disarms you. 'Too predictable,' he says. Defeat.", 130, 80)
                    }
                }
                1 => { // Form III
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 25.0 {
                        (true, "🛡️ You defend perfectly, blocking every attack! The Arena Master exhausts himself. At the perfect moment, you strike. Victory through patience!", 480, 320)
                    } else {
                        (false, "😓 Your defense is good but not perfect. One strike gets through your guard. The Arena Master wins on points. Close fight!", 180, 120)
                    }
                }
                2 => { // Form V
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance + 15.0 {
                        (true, "⚡ You catch his blade and redirect it! Using his own force against him, you deliver a crushing counter. The arena erupts in cheers!", 470, 310)
                    } else {
                        (false, "💫 He anticipates your counter and feints! You're thrown off balance. The Arena Master shows mercy but claims victory.", 150, 100)
                    }
                }
                3 => { // Form VII
                    let roll = rng.gen_range(0.0..100.0);
                    if roll < base_chance - 15.0 { // Very risky!
                        (true, "🔥 You channel raw emotion into pure power! Your onslaught is UNSTOPPABLE! The Arena Master yields, impressed and terrified. LEGENDARY WIN!", 550, 400)
                    } else {
                        (false, "😡 You lose control to your rage! The Arena Master easily dodges your reckless attacks and strikes you down. Power without control = defeat.", 100, 50)
                    }
                }
                _ => (false, "Time ran out!", 0, 0)
            }
        };

        msg.delete_reactions(ctx.serenity_context()).await.ok();

        let mut lock = ctx.data().saber_warriors.write().await;
        if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
            player.experience += xp;
            player.credits += credits;
            if success {
                player.quests_completed += 1;
                player.wins += 1;
            } else {
                player.losses += 1;
            }
            
            let xp_needed = player.level * 200;
            if player.experience >= xp_needed as u64 {
                player.level += 1;
                player.max_hp = 100 + (player.level * 5);
                player.experience = 0;
            }
        }
        drop(lock);
        ctx.data().save_saber_warriors().await?;

        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed(
                if success { "🏆 CHAMPION!" } else { "⚔️ Honorable Defeat" },
                format!("{}\n\n**Rewards:**\n• {} XP\n• {} Credits\n• Combat Experience", narrative, xp, credits),
                if success { serenity::Colour::GOLD } else { serenity::Colour::ORANGE },
            ))
        ).await?;
    } else {
        msg.edit(ctx.serenity_context(), serenity::EditMessage::new()
            .embed(base_embed("⏰ Forfeit", "You forfeit the match by not choosing a form!", serenity::Colour::DARK_GREY))
        ).await?;
    }

    Ok(())
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors")]
async fn sw_darthrevan(ctx: Context<'_>) -> Result<()> {
    if ctx.author().id.get() != BOT_OWNER_ID {
        return reply_embed(
            ctx,
            "⛔ Access Denied",
            "This legendary character is reserved for the Dark Lord himself.",
            serenity::Colour::DARK_RED,
        ).await;
    }

    let mut lock = ctx.data().saber_warriors.write().await;
    if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
        player.character = "Darth Revan".to_string();
        player.abilities = vec![
            "⚫ Force Storm".to_string(),
            "⚡ Force Lightning".to_string(),
            "🌌 Force Drain".to_string(),
            "⚔️ Lightsaber Mastery".to_string(),
            "🔮 Battle Meditation".to_string(),
            "💀 Death Field".to_string(),
            "🌀 Force Whirlwind".to_string(),
            "🔥 Saber Throw".to_string(),
        ];
        
        // Unlock ALL characters
        player.unlocked_characters = vec![
            "Darth Revan".to_string(),
            "Luke Skywalker".to_string(),
            "Rey".to_string(),
            "Ahsoka Tano".to_string(),
            "Obi-Wan Kenobi".to_string(),
            "Anakin Skywalker".to_string(),
            "Yoda".to_string(),
            "Mace Windu".to_string(),
            "Darth Vader".to_string(),
            "Darth Maul".to_string(),
            "Count Dooku".to_string(),
            "Kylo Ren".to_string(),
            "Qui-Gon Jinn".to_string(),
            "Plo Koon".to_string(),
        ];
        
        // Max out ALL stats
        player.level = 99;
        player.experience = 999999;
        player.credits = 9999999;
        player.wins = 9999;
        player.losses = 0;
        player.quests_completed = 9999;
        player.current_planet = "Korriban".to_string(); // Sith homeworld
        player.max_hp = 9999; // OP HP
        player.current_hp = 9999;
        player.last_quest_time = 0; // No cooldowns
    }
    drop(lock);
    ctx.data().save_saber_warriors().await?;

    reply_embed(
        ctx,
        "👑 Darth Revan - The Dark Lord Awakens",
        "**\"Savior, conqueror, hero, villain. You are all things, Revan... and yet you are nothing.\"**\n\n\
         You have unlocked the LEGENDARY Darth Revan!\n\n\
         🔥 **ULTIMATE ABILITIES:**\n\
         • ⚫ Force Storm\n\
         • ⚡ Force Lightning\n\
         • 🌌 Force Drain\n\
         • ⚔️ Lightsaber Mastery\n\
         • 🔮 Battle Meditation\n\
         • 💀 Death Field\n\
         • 🌀 Force Whirlwind\n\
         • 🔥 Saber Throw\n\n\
         📊 **MAXED STATS:**\n\
         • Level: 99 (MAX)\n\
         • HP: 9,999/9,999 ❤️ (GODMODE)\n\
         • Credits: 9,999,999 💰\n\
         • Wins: 9,999 | Losses: 0\n\
         • Quests: 9,999 completed\n\
         • ALL Characters Unlocked\n\n\
         🌌 **Current Location:** Korriban (Sith Homeworld)\n\n\
         The galaxy trembles before your power...",
        serenity::Colour::DARK_PURPLE,
    ).await
}

#[poise::command(prefix_command, slash_command, category = "Saber Warriors")]
async fn sw_minigame(ctx: Context<'_>) -> Result<()> {
    let player = get_or_create_player(ctx).await?;
    
    if player.character.is_empty() {
        return reply_embed(ctx, "No Character", "Use `/sw_start` first!", serenity::Colour::RED).await;
    }

    // Generate minigame data before any awaits
    let (name, desc, emojis, correct_emoji) = {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        
        let minigames = vec![
            ("Lightsaber Training", "Hit the training droid!", vec!["⬆️", "⬇️", "⬅️", "➡️"]),
            ("Force Focus", "Concentrate on the Force!", vec!["🔵", "🔴", "🟢", "🟡"]),
            ("Target Practice", "Deflect the blaster bolts!", vec!["1️⃣", "2️⃣", "3️⃣", "4️⃣"]),
        ];

        let selected = &minigames[rng.gen_range(0..minigames.len())];
        let correct_index = rng.gen_range(0..selected.2.len());
        let correct = selected.2[correct_index];
        (selected.0, selected.1, selected.2.clone(), correct)
    };

    let embed = base_embed(
        format!("🎮 Minigame: {}", name),
        format!("{}\n\nQuickly click the correct symbol: **{}**\n\nYou have 10 seconds!", desc, correct_emoji),
        serenity::Colour::DARK_TEAL,
    );

    // Create buttons for minigame choices
    let buttons: Vec<_> = emojis.iter().enumerate().map(|(i, emoji)| {
        serenity::CreateButton::new(format!("minigame_{}", i))
            .label(emoji.to_string())
            .style(serenity::ButtonStyle::Primary)
    }).collect();

    let components = vec![serenity::CreateActionRow::Buttons(buttons)];

    ctx.send(
        poise::CreateReply::default()
            .embed(embed)
            .components(components)
    ).await?;

    // Wait for button interaction
    if let Some(interaction) = serenity::ComponentInteractionCollector::new(ctx.serenity_context())
        .author_id(ctx.author().id)
        .channel_id(ctx.channel_id())
        .timeout(StdDuration::from_secs(10))
        .filter(move |i| i.data.custom_id.starts_with("minigame_"))
        .await
    {
        let choice_str = interaction.data.custom_id.strip_prefix("minigame_").unwrap_or("0");
        let index: usize = choice_str.parse().unwrap_or(0);
        let chosen_emoji = emojis.get(index).unwrap_or(&"");
        let success = *chosen_emoji == correct_emoji;

        let mut lock = ctx.data().saber_warriors.write().await;
        if let Some(player) = lock.players.get_mut(&ctx.author().id.get()) {
            if success {
                player.experience += 50;
            } else {
                player.experience += 10;
            }
            
            let xp_needed = player.level * 200;
            if player.experience >= xp_needed as u64 {
                player.level += 1;
                player.experience = 0;
            }
        }
        drop(lock);
        ctx.data().save_saber_warriors().await?;

        let result = if success {
            "✅ Perfect! +50 XP"
        } else {
            "❌ Missed! +10 XP for trying"
        };

        interaction.create_response(
            ctx.serenity_context(),
            serenity::CreateInteractionResponse::UpdateMessage(
                serenity::CreateInteractionResponseMessage::new()
                    .embed(base_embed("Minigame Results", result, if success { serenity::Colour::GOLD } else { serenity::Colour::ORANGE }))
                    .components(vec![])
            ),
        ).await?;
    }

    Ok(())
}

/* ---------- Utility ---------- */

#[poise::command(prefix_command, slash_command, guild_only, category = "Utility")]
async fn settings(ctx: Context<'_>) -> Result<()> {
    let guild_id = ctx.guild_id().context("This command only works in servers")?.get();
    let cfg = ctx.data().get_guild_config(guild_id).await;

    let desc = format!(
        "Welcome channel: {}\n\
         Log channel: {}\n\
         Bridge channel: {}\n\
         Bridge group: {}\n\
         Minecraft host: {}\n\
         Minecraft type: {}\n\
         Owner role: {}",
        cfg.welcome_channel.map(|id| format!("<#{}>", id)).unwrap_or("Not set".to_string()),
        cfg.log_channel.map(|id| format!("<#{}>", id)).unwrap_or("Not set".to_string()),
        cfg.bridge_channel.map(|id| format!("<#{}>", id)).unwrap_or("Not set".to_string()),
        cfg.bridge_name.clone().unwrap_or("Not set".to_string()),
        cfg.minecraft_host.clone().unwrap_or("Not set".to_string()),
        cfg.minecraft_type.clone().unwrap_or("Not set".to_string()),
        cfg.owner_role
            .map(|id| format!("<@&{}>", id))
            .unwrap_or("Not set".to_string()),
    );

    reply_embed(ctx, "Server settings", desc, serenity::Colour::BLURPLE).await
}

/* ---------- Seamless bridge event handler ---------- */

async fn bridge_event_handler(
    ctx: &serenity::Context,
    event: &serenity::FullEvent,
    _framework: poise::FrameworkContext<'_, Data, Error>,
) -> Result<()> {
    if let serenity::FullEvent::Message { new_message } = event {
        // Ignore bot messages to avoid loops
        if new_message.author.bot {
            return Ok(());
        }

        let guild_id = match new_message.guild_id {
            Some(id) => id.get(),
            None => return Ok(()), // DMs or unauthenticated
        };

        // Read config to see if this channel is a bridge channel for this guild
        let cfg = {
            let lock = _framework.user_data.config.read().await;
            lock.guilds.get(&guild_id).cloned().unwrap_or_default()
        };

        let Some(bridge_channel_id) = cfg.bridge_channel else { return Ok(()) };
        let Some(bridge_name) = cfg.bridge_name.clone() else { return Ok(()) };

        if new_message.channel_id.get() != bridge_channel_id {
            return Ok(()); // not a bridge message
        }

        // Forward to all other guilds sharing the same bridge name
        let store = _framework.user_data.config.read().await;
        for (gid, gcfg) in store.guilds.iter() {
            if *gid == guild_id {
                continue; // skip origin
            }
            if gcfg.bridge_name.as_deref() != Some(bridge_name.as_str()) {
                continue; // different bridge group
            }
            let Some(target_channel) = gcfg.bridge_channel else { continue };

            // Build embed similar to manual announce
            let embed = base_embed(
                "Cross-server announcement",
                &new_message.content,
                serenity::Colour::DARK_GREEN,
            )
            .field(
                "From server",
                ctx.http
                    .get_guild(serenity::GuildId::new(guild_id))
                    .await
                    .ok()
                    .map(|g| g.name)
                    .unwrap_or_else(|| "Unknown".to_string()),
                true,
            )
            .field(
                "By",
                new_message.author.name.clone(),
                true,
            );

            let _ = serenity::ChannelId::new(target_channel)
                .send_message(&ctx.http, serenity::CreateMessage::new().embed(embed))
                .await;
        }
    }
    Ok(())
}

/* ---------- Bot entry point ---------- */

#[tokio::main]
async fn main() -> Result<()> {
    let data = Data::load().await?;
    let token = env::var("DISCORD_TOKEN")
        .context("DISCORD_TOKEN is missing. Put it in `.env`.")?;

    let intents = serenity::GatewayIntents::non_privileged()
        | serenity::GatewayIntents::MESSAGE_CONTENT
        | serenity::GatewayIntents::GUILD_MEMBERS
        | serenity::GatewayIntents::GUILD_MESSAGES;

    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: vec![
                ping(),
                help(),
                setwelcome(),
                setlogs(),
                setbridge(),
                setownerrole(),
                announce(),
                wiki(),
                wikipedia(),
                search(),
                ask(),
                setminecraft(),
                mcstatus(),
                mcplayers(),
                ban(),
                mute(),
                unmute(),
                warn(),
                warnings(),
                clearwarnings(),
                purge(),
                lock(),
                unlock(),
                say(),
                speak(),
                settings(),
                minigame(),
                sw(),
                sw_duel(),
            ],
            prefix_options: poise::PrefixFrameworkOptions {
                prefix: Some(data.prefix.clone()),
                case_insensitive_commands: true,
                ..Default::default()
            },
            on_error: |err| Box::pin(async move {
                match err {
                    poise::FrameworkError::Command { error, ctx, .. } => {
                        eprintln!("Command error: {:?}", error);
                        let _ = ctx.say(format!("Error: {}", error)).await;
                    }
                    other => {
                        eprintln!("Framework error: {}", other);
                    }
                }
            }),
            event_handler: |ctx, event, framework, _user_data| {
                Box::pin(bridge_event_handler(ctx, event, framework))
            },
            pre_command: |ctx| Box::pin(async move {
                println!(
                    "Running command '{}' from {} ({})",
                    ctx.command().name,
                    ctx.author().name,
                    ctx.author().id
                );
            }),
            post_command: |ctx| Box::pin(async move {
                println!("Finished command '{}'", ctx.command().name);
            }),
            ..Default::default()
        })
        .setup(move |ctx, ready, framework| {
            let data = data.clone();
            Box::pin(async move {
                println!("Logged in as {}", ready.user.name);

                // Register commands globally for all servers
                poise::builtins::register_globally(ctx, &framework.options().commands).await?;
                println!("Registered slash commands globally");

                // Also register in dev guild for instant updates during development
                if DEV_GUILD_ID != 0 {
                    let guild_id = serenity::GuildId::new(DEV_GUILD_ID);
                    poise::builtins::register_in_guild(ctx, &framework.options().commands, guild_id).await?;
                    println!("Also registered in dev guild {}", DEV_GUILD_ID);
                }

                Ok(data)
            })
        })
        .build();

    let mut client = serenity::ClientBuilder::new(token, intents)
        .framework(framework)
        .await?;

    client.start().await?;
    Ok(())
}   