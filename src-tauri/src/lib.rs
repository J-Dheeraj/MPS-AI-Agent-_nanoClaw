// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/

use reqwest::{
    header::{CONTENT_LENGTH, CONTENT_TYPE, LOCATION},
    Client, Url,
};
use scraper::{Html, Selector};
use serde::Deserialize;
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    net::{IpAddr, ToSocketAddrs},
    time::Duration,
};

const DEFAULT_SEARXNG_BASE_URL: &str = "http://127.0.0.1:8080";
const MAX_QUERY_CHARS: usize = 500;
const MAX_DIRECT_PAGE_CHARS: usize = 12_000;
const MAX_SEARCH_OUTPUT_CHARS: usize = 18_000;
const MAX_DOWNLOAD_BYTES: usize = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const MAX_SEARXNG_RESULTS: usize = 10;
const MAX_RESULTS_TO_RETURN: usize = 6;
const MAX_RESULT_PAGES_TO_FETCH: usize = 3;

#[derive(Debug, Clone)]
struct RankedSearchResult {
    title: String,
    snippet: String,
    raw_content: String,
    url: String,
    host: String,
    engines: String,
    official_score: i32,
    relevance_score: f64,
    combined_score: f64,
}

#[derive(Debug, Deserialize)]
struct SearxngSearchResponse {
    #[serde(default)]
    results: Vec<SearxngResult>,
}

#[derive(Debug, Deserialize)]
struct SearxngResult {
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    engine: String,
    #[serde(default)]
    engines: Vec<String>,
    #[serde(default)]
    score: Option<f64>,
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

fn build_web_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("Mozilla/5.0 (compatible; MPS-AI-Agent/1.0; +local-tauri-app)")
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        // Direct webpage redirects are followed manually so every destination
        // can be revalidated for SSRF safety.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| format!("Failed to create web client: {error}"))
}

fn build_searxng_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("MPS-AI-Agent/1.0")
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|error| format!("Failed to create SearXNG client: {error}"))
}

fn clean_text(value: &str) -> String {
    value
        .replace('\u{00a0}', " ")
        .replace('\t', " ")
        .replace('\r', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn html_to_readable_text(html: &str) -> String {
    let document = Html::parse_document(html);

    let selectors = [
        "main",
        "article",
        "[role='main']",
        ".content",
        ".main-content",
        ".page-content",
        "#content",
        "#main",
        "body",
    ];

    let mut best_text = String::new();

    for selector_text in selectors {
        let selector = match Selector::parse(selector_text) {
            Ok(selector) => selector,
            Err(_) => continue,
        };

        let mut extracted_text = String::new();

        for element in document.select(&selector) {
            let text = element.text().collect::<Vec<_>>().join(" ");
            extracted_text.push_str(&text);
            extracted_text.push('\n');
        }

        let cleaned = clean_text(&extracted_text);

        if cleaned.len() > best_text.len() {
            best_text = cleaned;
        }

        if best_text.len() > 1_500 {
            break;
        }
    }

    remove_low_value_web_text(&best_text)
}

fn remove_low_value_web_text(value: &str) -> String {
    let low_value_phrases = [
        "skip to main content",
        "skip to content",
        "enable javascript",
        "cookie",
        "privacy statement",
        "terms of use",
        "share this page",
        "print this page",
        "back to top",
        "subscribe",
        "newsletter",
        "facebook",
        "twitter",
        "linkedin",
        "instagram",
        "youtube",
    ];

    let mut sentences = Vec::new();

    for part in value.split(['.', '\n']) {
        let cleaned = clean_text(part);

        if cleaned.len() < 20 {
            continue;
        }

        let lower = cleaned.to_lowercase();
        let is_low_value = low_value_phrases
            .iter()
            .any(|phrase| lower.contains(phrase));

        if !is_low_value {
            sentences.push(cleaned);
        }
    }

    if sentences.is_empty() {
        return clean_text(value);
    }

    sentences.join(". ")
}

fn is_private_or_reserved_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ipv4) => {
            ipv4.is_private()
                || ipv4.is_loopback()
                || ipv4.is_link_local()
                || ipv4.is_unspecified()
                || ipv4.is_broadcast()
                || ipv4.is_documentation()
                || ipv4.octets()[0] == 0
                || ipv4.octets()[0] >= 224
        }
        IpAddr::V6(ipv6) => {
            ipv6.is_loopback()
                || ipv6.is_unspecified()
                || ipv6.is_unique_local()
                || ipv6.is_unicast_link_local()
                || ipv6.segments()[0] & 0xffc0 == 0xfe80
        }
    }
}

fn is_blocked_hostname(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_lowercase();

    lower == "localhost"
        || lower.ends_with(".localhost")
        || lower == "local"
        || lower.ends_with(".local")
        || lower == "metadata"
        || lower == "metadata.google.internal"
        || lower == "169.254.169.254"
}

async fn validate_public_https_url(raw_url: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw_url)
        .map_err(|error| format!("Invalid URL: {error}"))?;

    if parsed.scheme() != "https" {
        return Err("Only https:// URLs are allowed.".to_string());
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URLs containing usernames or passwords are not allowed.".to_string());
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| "URL must contain a valid hostname.".to_string())?
        .trim_end_matches('.')
        .to_lowercase();

    if is_blocked_hostname(&host) {
        return Err("Local or private network addresses are not allowed.".to_string());
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_or_reserved_ip(ip) {
            return Err(
                "Private, loopback, link-local, or reserved IP addresses are not allowed."
                    .to_string(),
            );
        }

        return Ok(parsed);
    }

    let host_for_lookup = host.clone();

    let resolved_addresses = tauri::async_runtime::spawn_blocking(move || {
        (host_for_lookup.as_str(), 443)
            .to_socket_addrs()
            .map(|addresses| addresses.map(|address| address.ip()).collect::<Vec<_>>())
    })
    .await
    .map_err(|error| format!("DNS validation task failed: {error}"))?
    .map_err(|error| format!("Could not resolve URL hostname: {error}"))?;

    if resolved_addresses.is_empty() {
        return Err("URL hostname did not resolve to any address.".to_string());
    }

    if resolved_addresses
        .iter()
        .any(|ip| is_private_or_reserved_ip(*ip))
    {
        return Err(
            "The hostname resolves to a private, loopback, link-local, or reserved address."
                .to_string(),
        );
    }

    Ok(parsed)
}

fn validate_searxng_base_url(raw_url: &str) -> Result<Url, String> {
    let mut parsed = Url::parse(raw_url)
        .map_err(|error| format!("Invalid SEARXNG_BASE_URL: {error}"))?;

    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("SEARXNG_BASE_URL must use http:// or https://.".to_string());
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(
            "SEARXNG_BASE_URL must not contain a username or password.".to_string()
        );
    }

    if parsed.host_str().is_none() {
        return Err("SEARXNG_BASE_URL must contain a hostname.".to_string());
    }

    parsed.set_query(None);
    parsed.set_fragment(None);

    Ok(parsed)
}

fn is_allowed_text_content_type(content_type: Option<&str>) -> bool {
    let Some(value) = content_type else {
        return false;
    };

    let lower = value.to_lowercase();

    lower.starts_with("text/html")
        || lower.starts_with("text/plain")
        || lower.starts_with("application/xhtml+xml")
}

fn looks_like_good_text(value: &str) -> bool {
    let trimmed = value.trim();

    if trimmed.len() < 180 {
        return false;
    }

    let total = trimmed.chars().count().max(1);
    let alphabetic = trimmed.chars().filter(|ch| ch.is_alphabetic()).count();
    let control = trimmed
        .chars()
        .filter(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        .count();

    let alphabetic_ratio = alphabetic as f64 / total as f64;
    let control_ratio = control as f64 / total as f64;

    alphabetic_ratio >= 0.35 && control_ratio <= 0.01
}

fn hostname_matches_domain(host: &str, domain: &str) -> bool {
    let host = host.trim_end_matches('.').to_lowercase();
    let domain = domain.trim_end_matches('.').to_lowercase();

    host == domain || host.ends_with(&format!(".{domain}"))
}

fn official_source_score_for_host(host: &str) -> i32 {
    let official_domains = [
        ("parliament.gov.sg", 100),
        ("eld.gov.sg", 100),
        ("pmo.gov.sg", 100),
        ("cpf.gov.sg", 100),
        ("hdb.gov.sg", 100),
        ("moh.gov.sg", 100),
        ("msf.gov.sg", 100),
        ("mom.gov.sg", 100),
        ("ica.gov.sg", 100),
        ("moe.gov.sg", 100),
        ("judiciary.gov.sg", 100),
        ("police.gov.sg", 100),
        ("iras.gov.sg", 100),
        ("lta.gov.sg", 100),
        ("nea.gov.sg", 100),
        ("mindef.gov.sg", 100),
        ("mha.gov.sg", 100),
        ("mlaw.gov.sg", 100),
        ("mof.gov.sg", 100),
        ("mti.gov.sg", 100),
        ("mnd.gov.sg", 100),
        ("aic.sg", 95),
        ("skillsfuture.gov.sg", 95),
        ("wsg.gov.sg", 95),
        ("ecda.gov.sg", 95),
        ("pa.gov.sg", 90),
        ("gov.sg", 90),
        ("go.gov.sg", 85),
        ("nyp.edu.sg", 80),
        ("case.org.sg", 75),
    ];

    for (domain, score) in official_domains {
        if hostname_matches_domain(host, domain) {
            return score;
        }
    }

    if host.ends_with(".gov.sg") {
        return 95;
    }

    if host.ends_with(".edu.sg") {
        return 70;
    }

    if hostname_matches_domain(host, "wikipedia.org") {
        return 20;
    }

    0
}

fn query_terms(query: &str) -> Vec<String> {
    let stop_words = [
        "the", "a", "an", "is", "are", "was", "were", "of", "for", "to", "in", "on",
        "and", "or", "who", "what", "when", "where", "which", "how", "current",
        "latest", "official", "authoritative", "primary", "source", "singapore",
        "site",
    ];

    let mut terms = Vec::new();

    for raw in query.split_whitespace() {
        let term = raw
            .trim_matches(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-')
            .to_lowercase();

        if term.len() < 3
            || stop_words.contains(&term.as_str())
            || term.starts_with("site:")
            || terms.iter().any(|existing| existing == &term)
        {
            continue;
        }

        terms.push(term);
    }

    terms.truncate(20);
    terms
}

fn lexical_relevance_score(query: &str, title: &str, snippet: &str, raw_content: &str) -> f64 {
    let terms = query_terms(query);

    if terms.is_empty() {
        return 0.0;
    }

    let title_lower = title.to_lowercase();
    let snippet_lower = snippet.to_lowercase();
    let raw_lower = truncate_chars(raw_content, 4_000).to_lowercase();

    let mut score = 0.0;

    for term in terms.iter() {
        if title_lower.contains(term) {
            score += 4.0;
        }

        if snippet_lower.contains(term) {
            score += 2.0;
        }

        if raw_lower.contains(term) {
            score += 1.0;
        }
    }

    score / terms.len() as f64
}

fn combined_search_score(
    searxng_score: f64,
    official_score: i32,
    lexical_score: f64,
    has_good_raw_content: bool,
) -> f64 {
    let official_component = official_score as f64 / 100.0;
    let content_bonus = if has_good_raw_content { 0.12 } else { 0.0 };
    let normalized_searxng_score = searxng_score.clamp(0.0, 1.0);

    (normalized_searxng_score * 0.35)
        + (official_component * 0.35)
        + (lexical_score.min(6.0) / 6.0 * 0.30)
        + content_bonus
}

async fn read_response_with_limit(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    if let Some(content_length) = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
    {
        if content_length > max_bytes {
            return Err(format!(
                "Page is too large to download safely ({} bytes).",
                content_length
            ));
        }
    }

    let mut body = Vec::new();

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("Failed while reading page content: {error}"))?
    {
        if body.len() + chunk.len() > max_bytes {
            return Err("Page exceeded the maximum safe download size.".to_string());
        }

        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

async fn fetch_url_text_with_client(
    client: &Client,
    raw_url: &str,
    max_chars: usize,
) -> Result<String, String> {
    let mut current_url = validate_public_https_url(raw_url).await?;

    for _ in 0..=MAX_REDIRECTS {
        let response = client
            .get(current_url.clone())
            .send()
            .await
            .map_err(|error| format!("Failed to fetch URL: {error}"))?;

        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| {
                    "Redirect response did not contain a valid Location header.".to_string()
                })?;

            let redirected_url = current_url
                .join(location)
                .map_err(|error| format!("Invalid redirect URL: {error}"))?;

            current_url = validate_public_https_url(redirected_url.as_str()).await?;
            continue;
        }

        if !response.status().is_success() {
            return Err(format!(
                "Website returned an error status: {}",
                response.status()
            ));
        }

        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok());

        if !is_allowed_text_content_type(content_type) {
            return Err(format!(
                "Unsupported content type: {}. Only normal text or HTML webpages are allowed.",
                content_type.unwrap_or("unknown")
            ));
        }

        let body = read_response_with_limit(response, MAX_DOWNLOAD_BYTES).await?;

        let html = String::from_utf8_lossy(&body);
        let readable_text = html_to_readable_text(&html);

        if !looks_like_good_text(&readable_text) {
            return Err(
                "The page content was empty, garbled, too short, or not useful text."
                    .to_string(),
            );
        }

        return Ok(truncate_chars(&readable_text, max_chars));
    }

    Err("Too many redirects.".to_string())
}

#[tauri::command]
async fn fetch_web_page(url: String) -> Result<String, String> {
    let client = build_web_client()?;
    fetch_url_text_with_client(&client, &url, MAX_DIRECT_PAGE_CHARS).await
}

fn result_engine_text(result: &SearxngResult) -> String {
    if !result.engines.is_empty() {
        return result.engines.join(", ");
    }

    if !result.engine.trim().is_empty() {
        return result.engine.trim().to_string();
    }

    "unknown".to_string()
}

async fn searxng_search(
    search_client: &Client,
    page_client: &Client,
    base_url: &Url,
    query: &str,
) -> Result<Vec<RankedSearchResult>, String> {
    let search_url = base_url
        .join("search")
        .map_err(|error| format!("Could not build SearXNG search URL: {error}"))?;

    let response = search_client
        .get(search_url)
        .query(&[
            ("q", query),
            ("format", "json"),
            ("categories", "general"),
            ("language", "en"),
            ("safesearch", "1"),
        ])
        .send()
        .await
        .map_err(|error| format!("SearXNG search request failed: {error}"))?;

    if response.status().as_u16() == 403 {
        return Err(
            "SearXNG returned 403 Forbidden. Enable JSON output in the SearXNG search formats configuration."
                .to_string(),
        );
    }

    if !response.status().is_success() {
        let status = response.status();
        let error_text = truncate_chars(&response.text().await.unwrap_or_default(), 1_000);

        return Err(format!(
            "SearXNG search returned status {status}: {error_text}"
        ));
    }

    let data = response
        .json::<SearxngSearchResponse>()
        .await
        .map_err(|error| format!("Could not parse SearXNG JSON response: {error}"))?;

    let mut seen_urls = HashSet::new();
    let mut ranked_results = Vec::new();

    for (index, result) in data
        .results
        .into_iter()
        .take(MAX_SEARXNG_RESULTS)
        .enumerate()
    {
        let parsed_url = match Url::parse(&result.url) {
            Ok(url) => url,
            Err(_) => continue,
        };

        if parsed_url.scheme() != "https" {
            continue;
        }

        let Some(host) = parsed_url.host_str() else {
            continue;
        };

        let host = host.trim_end_matches('.').to_lowercase();

        if is_blocked_hostname(&host) {
            continue;
        }

        let normalized_url = parsed_url.to_string();

        if !seen_urls.insert(normalized_url.clone()) {
            continue;
        }

        let title = clean_text(&result.title);
        let snippet = clean_text(&result.content);

        if title.is_empty() && snippet.is_empty() {
            continue;
        }

        let official_score = official_source_score_for_host(&host);
        let lexical_score = lexical_relevance_score(query, &title, &snippet, "");

        // Some SearXNG instances return a score; others do not. Use a stable
        // position-based fallback when no score is present.
        let position_fallback = 1.0 / ((index + 1) as f64);
        let searxng_score = result.score.unwrap_or(position_fallback).clamp(0.0, 1.0);

        let combined_score = combined_search_score(
            searxng_score,
            official_score,
            lexical_score,
            false,
        );

        ranked_results.push(RankedSearchResult {
            title,
            snippet,
            raw_content: String::new(),
            url: normalized_url,
            host,
            engines: result_engine_text(&result),
            official_score,
            relevance_score: searxng_score,
            combined_score,
        });
    }

    ranked_results.sort_by(|a, b| {
        b.combined_score
            .partial_cmp(&a.combined_score)
            .unwrap_or(Ordering::Equal)
    });

    // Enrich only the strongest few results with safely fetched page content.
    // This improves Qwen's evidence quality without fetching every search result.
    let fetch_count = ranked_results.len().min(MAX_RESULT_PAGES_TO_FETCH);

    for result in ranked_results.iter_mut().take(fetch_count) {
        if let Ok(content) =
            fetch_url_text_with_client(page_client, &result.url, 5_000).await
        {
            if looks_like_good_text(&content) {
                result.raw_content = content;

                let lexical_score = lexical_relevance_score(
                    query,
                    &result.title,
                    &result.snippet,
                    &result.raw_content,
                );

                result.combined_score = combined_search_score(
                    result.relevance_score,
                    result.official_score,
                    lexical_score,
                    true,
                );
            }
        }
    }

    ranked_results.sort_by(|a, b| {
        b.combined_score
            .partial_cmp(&a.combined_score)
            .unwrap_or(Ordering::Equal)
    });

    // Keep source diversity: normally no more than 2 results per hostname.
    let mut host_counts = HashMap::<String, usize>::new();
    let mut diverse_results = Vec::new();

    for result in ranked_results {
        let count = host_counts.entry(result.host.clone()).or_insert(0);

        if *count >= 2 {
            continue;
        }

        *count += 1;
        diverse_results.push(result);

        if diverse_results.len() >= MAX_RESULTS_TO_RETURN {
            break;
        }
    }

    Ok(diverse_results)
}

fn format_search_results(query: &str, results: &[RankedSearchResult]) -> String {
    let mut sections = Vec::new();

    sections.push(format!(
        "Search provider: Web Search via local SearXNG\nSearch query used: {query}\nSearch results returned: {}",
        results.len()
    ));

    sections.push(
        "Source handling: Results are ranked using search result position/score, verified hostname authority, query-term relevance, safely fetched page content where available, and source diversity."
            .to_string(),
    );

    for (index, result) in results.iter().enumerate() {
        let official = if result.official_score >= 75 {
            "Yes"
        } else {
            "No"
        };

        let content = if !result.raw_content.is_empty() {
            result.raw_content.clone()
        } else if !result.snippet.is_empty() {
            result.snippet.clone()
        } else {
            "No usable extracted content was returned.".to_string()
        };

        sections.push(format!(
            "SEARCH RESULT {}\n\
             Title: {}\n\
             URL: {}\n\
             Domain: {}\n\
             Search engines: {}\n\
             Official / authoritative source: {}\n\
             Authority score: {}\n\
             Search relevance score: {:.3}\n\
             Combined backend score: {:.3}\n\
             Snippet: {}\n\
             Content:\n{}",
            index + 1,
            result.title,
            result.url,
            result.host,
            result.engines,
            official,
            result.official_score,
            result.relevance_score,
            result.combined_score,
            result.snippet,
            content
        ));
    }

    truncate_chars(
        &sections.join("\n\n====================\n\n"),
        MAX_SEARCH_OUTPUT_CHARS,
    )
}

// Main web-search tool used by App.tsx.
// App.tsx calls invoke("search_web", { query }), then this Rust command
// calls the local SearXNG server and returns structured source results to Qwen.
#[tauri::command]
async fn search_web(query: String) -> Result<String, String> {
    let cleaned_query = clean_text(query.trim());

    if cleaned_query.is_empty() {
        return Err("Search query cannot be empty.".to_string());
    }

    if cleaned_query.chars().count() > MAX_QUERY_CHARS {
        return Err(format!(
            "Search query is too long. Maximum length is {MAX_QUERY_CHARS} characters."
        ));
    }

    let base_url_raw = std::env::var("SEARXNG_BASE_URL")
        .unwrap_or_else(|_| DEFAULT_SEARXNG_BASE_URL.to_string());

    let base_url = validate_searxng_base_url(&base_url_raw)?;

    let search_client = build_searxng_client()?;
    let page_client = build_web_client()?;

    let results =
        searxng_search(&search_client, &page_client, &base_url, &cleaned_query).await?;

    if results.is_empty() {
        return Err(
            "SearXNG returned no usable, secure, or relevant search results.".to_string(),
        );
    }

    Ok(format_search_results(&cleaned_query, &results))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            fetch_web_page,
            search_web
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
