//! YouTube's stream cipher solved in-process, ported from Firebird's extractor.
//!
//! Web-client stream URLs carry a scrambled signature (`s`) and a throttling parameter (`n`)
//! that only YouTube's own player script (`base.js`) can transform. Rather than parsing the
//! 3 MB script with a JavaScript AST parser, a small community recipe per player version names
//! the two functions to call; a hook exporting them is spliced into the player's closure, and
//! the result is compiled once into stripped QuickJS bytecode (`.qbc`) cached on disk. Solving
//! then only loads bytecode: no Deno, Node or yt-dlp process is involved.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use rquickjs::{Context, Runtime, qjs};
use serde::{Deserialize, Serialize};
use url::{Url, form_urlencoded};

/// Community registries of per-player cipher recipes, the same ones Firebird reads.
const RECIPE_SOURCES: [&str; 2] = [
    "https://raw.githubusercontent.com/ZemerTeam/zemer-cipher/master/library/src/main/assets/player_configs.json",
    "https://raw.githubusercontent.com/MetrolistGroup/faraday/master/registry/player_configs.json",
];
const RECIPES_FILE: &str = "player_recipes.json";
/// The registries are asked again for an unknown player at most this often.
const REFRESH_MIN_INTERVAL: Duration = Duration::from_secs(300);
/// YouTube rolls out player versions every few days; which one is current is asked hourly.
const PLAYER_TTL: Duration = Duration::from_secs(3600);
const QUICKJS_STACK_SIZE: usize = 64 << 20;
/// Far longer than compiling or solving takes; a hung script would hold up every song.
const JS_LIMIT: Duration = Duration::from_secs(30);
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);
const PLAYER_IIFE_CLOSE: &str = "})(_yt_player);";
const QUICKJS_BROWSER_SHIM: &str = "var _yt_player = globalThis._yt_player || {};";
/// Just enough of a browser for `base.js` to run its closure outside one.
const BROWSER_GLOBALS: &str = r#"
    var self = globalThis;
    var window = globalThis;
    var navigator = { cookieEnabled: true, userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36", language: "en-US", languages: ["en-US", "en"], platform: "Win32", onLine: true };
    var location = { href: "https://www.youtube.com/", protocol: "https:", host: "www.youtube.com", hostname: "www.youtube.com", origin: "https://www.youtube.com", pathname: "/", search: "", hash: "" };
    var document = {
        URL: location.href, cookie: "", location: location, documentElement: { style: {} },
        head: { appendChild: function() {} }, body: { appendChild: function() {} },
        createElement: function() { return { style: {}, setAttribute: function() {}, getElementsByTagName: function() { return []; }, appendChild: function() {} }; },
        getElementsByTagName: function() { return []; }, getElementById: function() { return null; },
        querySelector: function() { return null; }, querySelectorAll: function() { return []; },
        addEventListener: function() {}, removeEventListener: function() {}
    };
    function XMLHttpRequest() { this.open = function() {}; this.send = function() {}; this.setRequestHeader = function() {}; this.addEventListener = function() {}; this.removeEventListener = function() {}; }
    function fetch() { return Promise.resolve({ ok: false, status: 200, text: function() { return Promise.resolve(""); }, json: function() { return Promise.resolve({}); } }); }
    function setTimeout() { return 0; }
    function clearTimeout() {}
    function setInterval() { return 0; }
    function clearInterval() {}
    var performance = { now: function() { return Date.now(); } };
    var localStorage = { getItem: function() { return null; }, setItem: function() {}, removeItem: function() {} };
    var sessionStorage = localStorage;
    var matchMedia = function() { return { matches: false, addListener: function() {}, removeListener: function() {} }; };
    var addEventListener = function() {};
    var removeEventListener = function() {};
    var console = { log: function() {}, warn: function() {}, error: function() {}, debug: function() {} };
"#;

/// Validated cipher invocation recipe for a specific YouTube player revision hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PlayerRecipe {
    pub sts: Option<i64>,
    pub sig_call: String,
    pub n_ctor: String,
}

#[derive(Deserialize)]
struct RemoteRegistryPayload {
    #[serde(default)]
    players: HashMap<String, RemotePlayerEntry>,
}

#[derive(Deserialize)]
struct RemotePlayerEntry {
    sig: String,
    #[serde(rename = "nClass")]
    n_class: String,
    #[serde(default)]
    sts: Option<i64>,
    #[serde(default)]
    aliases: Vec<String>,
}

/// Whether `sig_call` has the shape `ident(int, …, INPUT, …)` with exactly one `INPUT`, and
/// `n_ctor` is a short bare identifier: recipes come from the network and are spliced into
/// code, so nothing else may get through.
pub(crate) fn is_valid_recipe(sig_call: &str, n_ctor: &str) -> bool {
    is_valid_js_ident(n_ctor) && is_valid_sig_template(sig_call)
}

fn is_valid_player_hash(hash: &str) -> bool {
    (6..=16).contains(&hash.len()) && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_valid_js_ident(ident: &str) -> bool {
    let bytes = ident.as_bytes();
    if bytes.is_empty() || bytes.len() > 12 || matches!(ident, "eval" | "Function") {
        return false;
    }
    let first_ok = bytes[0].is_ascii_alphabetic() || bytes[0] == b'_' || bytes[0] == b'$';
    first_ok && bytes.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
}

fn is_valid_sig_template(sig: &str) -> bool {
    let Some((name, rest)) = sig.split_once('(') else { return false };
    let Some(args) = rest.strip_suffix(')') else { return false };
    if !is_valid_js_ident(name) {
        return false;
    }
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    if parts.len() > 4 {
        return false;
    }
    let mut saw_input = false;
    for part in parts {
        if part == "INPUT" {
            if saw_input {
                return false;
            }
            saw_input = true;
        } else if part.parse::<i64>().is_err() {
            return false;
        }
    }
    saw_input
}

/// Merges a registry document into `out`; returns how many player keys it added or updated.
pub(crate) fn merge_registry_json(raw_json: &str, out: &mut HashMap<String, PlayerRecipe>) -> usize {
    let Ok(payload) = serde_json::from_str::<RemoteRegistryPayload>(raw_json) else { return 0 };
    let mut count = 0;
    for (hash, entry) in payload.players {
        if !is_valid_player_hash(&hash) || !is_valid_recipe(&entry.sig, &entry.n_class) {
            continue;
        }
        let recipe = PlayerRecipe { sts: entry.sts, sig_call: entry.sig, n_ctor: entry.n_class };
        for alias in entry.aliases.into_iter().filter(|a| is_valid_player_hash(a)) {
            out.insert(alias, recipe.clone());
            count += 1;
        }
        out.insert(hash, recipe);
        count += 1;
    }
    count
}

/// Splices hooks exporting the recipe's functions as `_result.sig` and `_result.n` into the
/// end of the player's closure, where they are in scope.
pub(crate) fn instrument_player_script(base_js: &str, recipe: &PlayerRecipe) -> String {
    let sig_expr = recipe.sig_call.replace("INPUT", "v");
    let n_ctor = &recipe.n_ctor;
    let hook = format!(
        ";try{{_result.sig=function(v){{return {sig_expr};}};}}catch(_e){{}}\
         try{{_result.n=function(v){{\
           var u=new g.{n_ctor}('https://x.googlevideo.com/videoplayback?n='+v,true);\
           var t=u.get('n');return (t&&t!==v)?t:v;\
         }};}}catch(_e){{}}{PLAYER_IIFE_CLOSE}"
    );
    let body = match base_js.rfind(PLAYER_IIFE_CLOSE) {
        Some(idx) => format!("{}{hook}{}", &base_js[..idx], &base_js[idx + PLAYER_IIFE_CLOSE.len()..]),
        None => format!("{base_js}\n{hook}"),
    };
    format!("{QUICKJS_BROWSER_SHIM}\n{body}")
}

fn new_runtime() -> Result<Runtime> {
    let rt = Runtime::new()?;
    rt.set_max_stack_size(QUICKJS_STACK_SIZE);
    let deadline = Instant::now() + JS_LIMIT;
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    Ok(rt)
}

fn js_err(ctx: &rquickjs::Ctx, err: rquickjs::Error) -> anyhow::Error {
    if matches!(err, rquickjs::Error::Exception) {
        let caught = ctx.catch();
        let message = caught.as_exception().and_then(|e| e.message());
        anyhow!("QuickJS: {}", message.unwrap_or_else(|| "exception".into()))
    } else {
        anyhow!("QuickJS: {err}")
    }
}

/// Compiles an instrumented player into stripped QuickJS bytecode that defines the global
/// `_r` with the two solvers.
pub(crate) fn compile_bytecode(instrumented_js: &str) -> Result<Vec<u8>> {
    let rt = new_runtime()?;
    let ctx = Context::full(&rt)?;
    // QuickJS's parser wants a NUL after the source.
    let src = format!("var _r = {{n: null, sig: null}};\n(function (_result) {{\n{instrumented_js}\n}})(_r);\n\0");
    ctx.with(|ctx| {
        let raw = ctx.as_raw().as_ptr();
        // SAFETY: `raw` is this live context; `src` is NUL-terminated and outlives the call; every
        // value and buffer QuickJS returns is freed exactly once below.
        unsafe {
            let flags = (qjs::JS_EVAL_TYPE_GLOBAL | qjs::JS_EVAL_FLAG_COMPILE_ONLY) as i32;
            let func = qjs::JS_Eval(raw, src.as_ptr().cast(), (src.len() - 1) as _, c"player.js".as_ptr(), flags);
            if qjs::JS_IsException(func) {
                return Err(js_err(&ctx, rquickjs::Error::Exception));
            }
            let mut len = 0;
            let flags =
                (qjs::JS_WRITE_OBJ_BYTECODE | qjs::JS_WRITE_OBJ_STRIP_SOURCE | qjs::JS_WRITE_OBJ_STRIP_DEBUG) as i32;
            let buf = qjs::JS_WriteObject(raw, &mut len, func, flags);
            qjs::JS_FreeValue(raw, func);
            if buf.is_null() {
                bail!("QuickJS couldn't write the player's bytecode");
            }
            let out = std::slice::from_raw_parts(buf, len as usize).to_vec();
            qjs::js_free(raw, buf.cast());
            Ok(out)
        }
    })
}

/// Runs `n` and `sig` through the solvers in `bytecode`.
fn solve_bytecode(bytecode: &[u8], n: Option<&str>, sig: Option<&str>) -> Result<(Option<String>, Option<String>)> {
    if bytecode.is_empty() {
        bail!("empty player bytecode");
    }
    let rt = new_runtime()?;
    let ctx = Context::full(&rt)?;
    ctx.with(|ctx| {
        let _: rquickjs::Value = ctx.eval(BROWSER_GLOBALS).map_err(|e| js_err(&ctx, e))?;
        let raw = ctx.as_raw().as_ptr();
        // SAFETY: `raw` is this live context and `bytecode` outlives the call; `JS_EvalFunction`
        // consumes `func`, and its result is freed once.
        unsafe {
            let func =
                qjs::JS_ReadObject(raw, bytecode.as_ptr(), bytecode.len() as _, qjs::JS_READ_OBJ_BYTECODE as i32);
            if qjs::JS_IsException(func) {
                return Err(js_err(&ctx, rquickjs::Error::Exception));
            }
            let result = qjs::JS_EvalFunction(raw, func);
            if qjs::JS_IsException(result) {
                return Err(js_err(&ctx, rquickjs::Error::Exception));
            }
            qjs::JS_FreeValue(raw, result);
        }
        let run = |kind: &str, input: Option<&str>| -> Result<Option<String>> {
            let Some(input) = input.filter(|s| !s.is_empty()) else { return Ok(None) };
            let out: String =
                ctx.eval(format!("_r.{kind}({})", serde_json::to_string(input)?)).map_err(|e| js_err(&ctx, e))?;
            Ok(Some(out))
        };
        Ok((run("n", n)?, run("sig", sig)?))
    })
}

/// A playable URL from a direct stream URL or a `signatureCipher` query string: the signature
/// put in place and the `n` parameter unthrottled.
pub(crate) fn decipher_url_with_bytecode(url_or_cipher: &str, bytecode: &[u8]) -> Result<String> {
    let (url, s, sp) = if url_or_cipher.starts_with("https://") || url_or_cipher.starts_with("http://") {
        (url_or_cipher.to_owned(), None, "signature".to_owned())
    } else {
        let params: HashMap<String, String> = form_urlencoded::parse(url_or_cipher.as_bytes()).into_owned().collect();
        let url = params.get("url").cloned().context("cipher without a URL")?;
        let s = params.get("s").cloned().filter(|v| !v.is_empty());
        let sp = params.get("sp").cloned().filter(|v| !v.is_empty()).unwrap_or_else(|| "signature".into());
        (url, s, sp)
    };
    Url::parse(&url).context("cipher with an invalid URL")?;
    let n = query_param(&url, "n").filter(|v| !v.is_empty());
    if n.is_none() && s.is_none() {
        return Ok(url);
    }
    let (solved_n, solved_sig) = solve_bytecode(bytecode, n.as_deref(), s.as_deref())?;
    let mut url = url;
    if s.is_some() {
        url = append_query_param(&url, &sp, &solved_sig.context("the signature wasn't solved")?);
    }
    if let Some(solved_n) = solved_n {
        url = replace_query_param(&url, "n", &solved_n);
    }
    Ok(url)
}

fn query_param(url: &str, key: &str) -> Option<String> {
    Url::parse(url).ok()?.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned())
}

fn append_query_param(url: &str, name: &str, value: &str) -> String {
    let (base, fragment) = url.split_at(url.find('#').unwrap_or(url.len()));
    let sep = if base.ends_with('?') || base.ends_with('&') {
        ""
    } else if base.contains('?') {
        "&"
    } else {
        "?"
    };
    let pair = form_urlencoded::Serializer::new(String::new()).append_pair(name, value).finish();
    format!("{base}{sep}{pair}{fragment}")
}

fn replace_query_param(url: &str, name: &str, value: &str) -> String {
    let Ok(mut parsed) = Url::parse(url) else { return url.to_owned() };
    let kept: Vec<(String, String)> =
        parsed.query_pairs().filter(|(k, _)| k != name).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    parsed.query_pairs_mut().clear().extend_pairs(kept).append_pair(name, value);
    parsed.into()
}

/// `player\/5203c085\/` in iframe_api's script.
fn player_id(iframe: &str) -> Option<String> {
    iframe.match_indices("player").find_map(|(i, _)| {
        let rest = iframe[i + 6..].trim_start_matches(['\\', '/']);
        let id = rest.get(..8)?;
        (id.bytes().all(|b| b.is_ascii_hexdigit()) && rest[8..].starts_with(['\\', '/'])).then(|| id.to_owned())
    })
}

/// `signatureTimestamp:20732` (or `sts:20732`) in the player script.
fn signature_timestamp(base: &str) -> Option<i64> {
    ["signatureTimestamp", "sts"].iter().find_map(|key| {
        base.match_indices(key).find_map(|(i, _)| {
            let rest = base[i + key.len()..].trim_start().strip_prefix(':')?.trim_start();
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            (digits.len() == 5).then(|| digits.parse().ok()).flatten()
        })
    })
}

/// The current player, compiled and ready to solve with.
#[derive(Clone)]
pub(crate) struct CipherPlayer {
    pub sts: i64,
    pub bytecode: Arc<Vec<u8>>,
}

/// Keeps the current player's bytecode (`<id>.qbc`, `<id>.sts`) and the recipes on disk.
pub(crate) struct PlayerCipher {
    dir: PathBuf,
    active: tokio::sync::Mutex<Option<(CipherPlayer, Instant)>>,
    recipes: Mutex<HashMap<String, PlayerRecipe>>,
    last_refresh: Mutex<Option<Instant>>,
}

impl PlayerCipher {
    pub fn new(dir: PathBuf) -> Self {
        let recipes = fs::read_to_string(dir.join(RECIPES_FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { dir, active: Default::default(), recipes: Mutex::new(recipes), last_refresh: Mutex::new(None) }
    }

    /// The current player version, compiled; from disk once it was compiled before.
    pub async fn player(&self, http: &reqwest::Client) -> Result<CipherPlayer> {
        let mut active = self.active.lock().await;
        if let Some((player, _)) = active.as_ref().filter(|(_, at)| at.elapsed() < PLAYER_TTL) {
            return Ok(player.clone());
        }
        let player = self.prepare(http).await?;
        *active = Some((player.clone(), Instant::now()));
        Ok(player)
    }

    async fn prepare(&self, http: &reqwest::Client) -> Result<CipherPlayer> {
        let iframe = get_text(http, "https://www.youtube.com/iframe_api").await?;
        let id = player_id(&iframe).context("no player version in iframe_api")?;
        let (qbc, sts_file) = (self.dir.join(format!("{id}.qbc")), self.dir.join(format!("{id}.sts")));
        if let (Ok(bytecode), Ok(sts)) = (fs::read(&qbc), fs::read_to_string(&sts_file))
            && let Ok(sts) = sts.trim().parse::<i64>()
            && sts > 0
            && !bytecode.is_empty()
        {
            return Ok(CipherPlayer { sts, bytecode: Arc::new(bytecode) });
        }
        let recipe = self.recipe(http, &id).await.with_context(|| format!("no cipher recipe for player {id} yet"))?;
        let base =
            get_text(http, &format!("https://www.youtube.com/s/player/{id}/player_ias.vflset/en_US/base.js")).await?;
        let sts = signature_timestamp(&base).or(recipe.sts).filter(|&s| s > 0).context("no signatureTimestamp")?;
        let started = Instant::now();
        let bytecode =
            tokio::task::spawn_blocking(move || compile_bytecode(&instrument_player_script(&base, &recipe))).await??;
        tracing::info!("player {id} compiled to QuickJS bytecode in {:?}", started.elapsed());
        fs::create_dir_all(&self.dir)?;
        prune_other_players(&self.dir, &id);
        fs::write(&qbc, &bytecode)?;
        fs::write(&sts_file, sts.to_string())?;
        Ok(CipherPlayer { sts, bytecode: Arc::new(bytecode) })
    }

    async fn recipe(&self, http: &reqwest::Client, id: &str) -> Option<PlayerRecipe> {
        if let Some(recipe) = self.recipes.lock().unwrap().get(id).cloned() {
            return Some(recipe);
        }
        {
            let mut last = self.last_refresh.lock().unwrap();
            if last.is_some_and(|at| at.elapsed() < REFRESH_MIN_INTERVAL) {
                return None;
            }
            *last = Some(Instant::now());
        }
        let mut merged = self.recipes.lock().unwrap().clone();
        let mut updated = false;
        for source in RECIPE_SOURCES {
            match get_text(http, source).await {
                Ok(body) => {
                    updated |= merge_registry_json(&body, &mut merged) > 0;
                    if merged.contains_key(id) {
                        break;
                    }
                }
                Err(err) => tracing::warn!("cipher recipes ({source}): {err:#}"),
            }
        }
        if updated {
            if fs::create_dir_all(&self.dir).is_ok()
                && let Ok(json) = serde_json::to_string(&merged)
            {
                let _ = fs::write(self.dir.join(RECIPES_FILE), json);
            }
            *self.recipes.lock().unwrap() = merged;
        }
        self.recipes.lock().unwrap().get(id).cloned()
    }
}

async fn get_text(http: &reqwest::Client, url: &str) -> Result<String> {
    let response = http.get(url).timeout(HTTP_TIMEOUT).send().await.map_err(reqwest::Error::without_url)?;
    let response = response.error_for_status().map_err(reqwest::Error::without_url)?;
    Ok(response.text().await.map_err(reqwest::Error::without_url)?)
}

/// Each player is ~1 MB of bytecode; only the current one is kept, with the recipes.
fn prune_other_players(dir: &Path, current: &str) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != RECIPES_FILE && !name.starts_with(current) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipe_validation_accepts_safe_shapes_and_rejects_injection() {
        assert!(is_valid_recipe("Ii(25,558,INPUT)", "as"));
        assert!(is_valid_recipe("$a(INPUT)", "_n1"));
        assert!(is_valid_recipe("fn1(10, INPUT, -3)", "URL"));

        assert!(!is_valid_recipe("eval(INPUT);alert(1)", "as"));
        assert!(!is_valid_recipe("Ii(25,558,INPUT)", "as;alert(1)"));
        assert!(!is_valid_recipe("Ii(25,558)", "as"));
        assert!(!is_valid_recipe("Ii(INPUT,INPUT)", "as"));
        assert!(!is_valid_recipe("1bad(INPUT)", "as"));
    }

    #[test]
    fn merge_registry_resolves_aliases_and_skips_invalid_entries() {
        let json = r#"{
            "players": {
                "b485e332": {
                    "sig": "Ii(25,558,INPUT)",
                    "nClass": "as",
                    "sts": 20732,
                    "aliases": ["a3fe4c92", "not-hex!"]
                },
                "deadbeef": {
                    "sig": "alert(1)",
                    "nClass": "as"
                }
            }
        }"#;
        let mut map = HashMap::new();
        let inserted = merge_registry_json(json, &mut map);
        assert_eq!(inserted, 2);
        assert_eq!(map.get("b485e332").and_then(|r| r.sts), Some(20732));
        assert_eq!(map.get("a3fe4c92").map(|r| r.sig_call.as_str()), Some("Ii(25,558,INPUT)"));
        assert!(!map.contains_key("deadbeef"));
        assert!(!map.contains_key("not-hex!"));
    }

    #[test]
    fn compiles_instrumented_player_to_qbc_and_deciphers_sig_and_n() {
        let base_js = "var _yt_player={};(function(g){\
            function Ii(a,b,s){return s.split('').reverse().join('');}\
            g.as=function(url){this._n='unthrottled_'+url.split('n=')[1];};\
            g.as.prototype.get=function(k){return k==='n'?this._n:null;};\
        })(_yt_player);";
        let recipe = PlayerRecipe { sts: Some(20732), sig_call: "Ii(1,2,INPUT)".into(), n_ctor: "as".into() };
        let instrumented = instrument_player_script(base_js, &recipe);
        let bytecode = compile_bytecode(&instrumented).expect("compiles to stripped .qbc bytecode");
        assert!(!bytecode.is_empty());
        assert!(
            !String::from_utf8_lossy(&bytecode).contains("split('').reverse()"),
            "source text is stripped from .qbc bytecode"
        );

        let cipher = "s=terces&sp=sig&url=https%3A%2F%2Frr3.googlevideo.com%2Fvideoplayback%3Fitag%3D251%26n%3Dchal123";
        let resolved = decipher_url_with_bytecode(cipher, &bytecode).expect("deciphers cipher and n");
        let parsed = url::Url::parse(&resolved).unwrap();
        let query: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(query.get("sig").map(String::as_str), Some("secret"));
        assert_eq!(query.get("n").map(String::as_str), Some("unthrottled_chal123"));
        assert_eq!(query.get("itag").map(String::as_str), Some("251"));
    }

    #[test]
    fn finds_player_id_and_signature_timestamp() {
        let iframe = r"var a='https:\/\/www.youtube.com\/s\/player\/b485e332\/www-widgetapi.vflset'";
        assert_eq!(player_id(iframe).as_deref(), Some("b485e332"));
        assert_eq!(signature_timestamp("x={a:1,signatureTimestamp:20732,b:2}"), Some(20732));
        assert_eq!(signature_timestamp("sts:123,sts:20733"), Some(20733));
    }

    #[tokio::test]
    #[ignore = "online"]
    async fn compiles_and_solves_live_youtube_player_qbc() {
        let dir = std::env::temp_dir().join(format!("lastwave-live-qbc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let http = lastwave_core::http::client("lastwave-test/1.0").build().unwrap();
        let cipher = PlayerCipher::new(dir.clone());

        let cold_start = Instant::now();
        let player = cipher.player(&http).await.expect("prepares live player .qbc");
        let cold_elapsed = cold_start.elapsed();
        assert!(player.sts > 0 && !player.bytecode.is_empty());

        // Second load from disk cache via a fresh PlayerCipher instance.
        let warm_start = Instant::now();
        let cipher2 = PlayerCipher::new(dir.clone());
        let player2 = cipher2.player(&http).await.expect("loads cached .qbc from disk");
        let warm_load = warm_start.elapsed();
        assert_eq!(player.sts, player2.sts);

        let solve_start = Instant::now();
        let url = "https://rr3.googlevideo.com/videoplayback?itag=251&n=Zd9_a3b8K1xPqLmN9";
        let solved = decipher_url_with_bytecode(url, &player2.bytecode).expect("solves live n param");
        let solve_elapsed = solve_start.elapsed();
        assert_ne!(solved, url, "n parameter was transformed: {solved}");
        eprintln!(
            "live .qbc: sts={}, bytecode={} KB, cold={cold_elapsed:?}, warm_disk={warm_load:?}, solve={solve_elapsed:?}",
            player.sts,
            player.bytecode.len() / 1024
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
