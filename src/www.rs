use crate::structs::{Config, Item, RedditPost, RedditPostChildData, RedditToken};
use lru::LruCache;
use std::error::Error;
use std::io::Read;
use std::time::Duration;

pub fn get_posts(cache: &mut LruCache<String, Vec<u8>>) -> Result<Vec<Item>, Box<dyn Error>> {
    let conf: Config = confy::load("rrwidget", None)?;
    if !conf.is_valid() {
        return Err("Invalid config".into());
    }
    // Create client with timeouts
    let client: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_body(Some(Duration::from_secs(10)))
        .build()
        .into();

    let token: RedditToken = client
        .post("https://www.reddit.com/api/v1/access_token")
        .header("User-Agent", conf.agent())
        .header("Authorization", format!("Basic {}", conf.creds()))
        .send_form([
            ("grant_type", "password"),
            ("username", conf.reddit_user.as_str()),
            ("password", conf.reddit_pass.as_str()),
        ])
        .map_err(|e| format!("Failed to get token: {}", e))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("Failed to parse token: {}", e))?;

    let posts: RedditPost = client
        .get(&format!(
            "https://oauth.reddit.com/r/{}/new?limit=10",
            &conf.subreddit
        ))
        .header("Authorization", format!("Bearer {}", token.access_token))
        .header("User-Agent", conf.agent())
        .call()
        .map_err(|e| format!("Failed to get posts: {}", e))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("Failed to parse posts: {}", e))?;

    let data: Vec<RedditPostChildData> =
        posts.data.children.iter().map(|x| x.data.clone()).collect();

    let mut items: Vec<Item> = Vec::with_capacity(10);
    for x in &data {
        let mut image_data = x.preview.as_ref().map(|p| {
            if p.images.is_empty() {
                return Vec::new();
            }
            if cache.contains(&p.images[0].source.url) {
                return cache.get(&p.images[0].source.url).unwrap().clone();
            }
            let Ok(mut image) = client
                .get(&p.images[0].source.url)
                .header("User-Agent", conf.agent())
                .call()
            else {
                return Vec::new();
            };
            let len: usize = match image.headers().get("Content-Length") {
                Some(l) => match l.to_str().ok().and_then(|s| s.parse().ok()) {
                    Some(n) => n,
                    None => return Vec::new(),
                },
                None => return Vec::new(),
            };
            let mut buf = Vec::with_capacity(len);
            match image.body_mut().as_reader().take(10_000_000).read_to_end(&mut buf) {
                Ok(_) => {
                    cache.put(p.images[0].source.url.clone(), buf.clone());
                    buf
                }
                Err(_) => Vec::new(),
            }
        });
        if let Some(img) = image_data.as_ref() {
            if img.is_empty() {
                image_data = None;
            }
        }
        items.push(Item {
            id: x.name.clone(),
            title: x.title.clone(),
            url: x.url.clone(),
            created: x.created(),
            image_data,
        });
    }

    if let Err(e) = client
        .post("https://www.reddit.com/api/v1/revoke_token")
        .header("Authorization", format!("Basic {}", conf.creds()))
        .send_form([("token", token.access_token.as_str())])
    {
        eprintln!("Failed to revoke token (non-fatal): {}", e);
    }

    Ok(items)
}
