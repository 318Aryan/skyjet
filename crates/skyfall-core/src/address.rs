//! What the address of a page says: which site it is, and whether a link may take the place of the page that is open.
use anyhow::{Result, ensure};

/// Host of a link or of what an address bar shows, which leaves out the scheme and often "www.".
pub fn host(address: &str) -> String {
    let a = address.trim().to_lowercase();
    let a = a.split_once("://").map_or(a.as_str(), |(_, rest)| rest);
    let a = a.split(['/', '?', '#']).next().unwrap_or_default();
    a.strip_prefix("www.").unwrap_or(a).to_owned()
}

/// A site without a path, query or fragment.
pub fn front_page(address: &str) -> bool {
    let a = address.trim();
    let a = a.split_once("://").map_or(a, |(_, rest)| rest);
    a.find(['/', '?', '#']).is_none_or(|i| &a[i..] == "/")
}

/// Whether what an address bar shows is the site of a link to a front page. Google's host has other things on it, such as Maps.
pub fn on_site(now: &str, url: &str) -> bool { host(now) == host(url) && (!host(url).starts_with("google.") || front_page(now)) }

pub fn is_search(address: &str) -> bool { address_parts(address).iter().any(|p| p == "search" || p.split_once('=').is_some_and(|(k, _)| ["q", "k", "query", "term", "_nkw", "search", "search_query", "keywords"].contains(&k))) }

/// Whether a search may go into the tab that shows `now`: the same site with its front page or results of the same kind. A product keeps the
/// words it was found with in its address, and a mail those of its search, so the whole way to the page counts.
pub fn search_tab(now: &str, url: &str) -> bool {
    let url = own_shop(now, url);
    let way = |a: &str| {
        let a = a.trim().to_lowercase();
        let all: Vec<String> = a.split_once("://").map_or(a.as_str(), |(_, r)| r).split('?').next().unwrap_or_default().split(['/', '#']).skip(1).filter(|p| !p.is_empty()).map(str::to_owned).collect();
        let end = all.iter().position(|p| p == "search").map_or(all.len(), |n| n + 1);
        (all.len(), all[..end].to_vec())
    };
    is_search(&url) && !url.ends_with('#') && host(now) == host(&url) && (front_page(now) || is_search(now) && way(now) == way(&url))
}

/// Which of these tabs, used last first, a link goes to: one of the site, for a search one that it may replace, or for a longer link one with that very page.
/// None also if the site is in front already. The flag says that a tab is the one in front.
pub fn pick_tab<'a>(tabs: impl Iterator<Item = (&'a str, bool)>, url: &str) -> Option<usize> {
    let bare = |a: &str| { let a = a.trim(); let a = a.split_once("://").map_or(a, |(_, r)| r); a.strip_prefix("www.").unwrap_or(a).trim_end_matches('/').to_owned() };
    let fits: Vec<(usize, bool)> = tabs.enumerate().filter(|(_, (a, _))| if front_page(url) { on_site(a, url) } else { bare(a) == bare(url) || search_tab(a, url) }).map(|(n, (_, front))| (n, front)).collect();
    fits.first().filter(|_| !fits.iter().any(|f| f.1)).map(|f| f.0)
}

/// Whether a tab's title looks like a page of the site: its name stands last ("lofi - YouTube"), or first before a slogan.
/// shortcut: sites whose titles do not have the name of their address are missed; add theirs to `names`.
pub fn titled(title: &str, url: &str) -> bool {
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let host = host(url);
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    // "amazon.co.uk" is Amazon, not "co".
    let end = n - if n > 2 && ["co", "com", "org", "net", "ac", "gov"].contains(&labels[n - 2]) { 2 } else { 1 };
    if end == 0 { return false; }
    let mut names = vec![squash(&host), match &labels[..end - 1] { [] | ["web" | "app" | "open" | "m"] => labels[end - 1].into(), sub => format!("{}{}", labels[end - 1], sub.concat()) }];
    match host.as_str() { "mail.google.com" => names.push("gmail".into()), "outlook.live.com" | "outlook.office.com" => names.push("outlook".into()), _ => {} }

    let words: Vec<&str> = title.split_whitespace().collect();
    let mut parts: Vec<&[&str]> = words.split(|w| matches!(*w, "-" | "–" | "—" | "|" | "·" | "•" | "/" | ":")).collect();
    // Without the count of what is new: "(3) YouTube".
    let key = |p: &[&str]| squash(&p[usize::from(p.first().is_some_and(|w| w.starts_with('(') && w.ends_with(')')))..].concat());
    // Browsers add what a tab is doing.
    let state = |k: &str| ["audioplaying", "audiomuted", "pinned", "sleeping"].contains(&k) || k.contains("memoryusage") || k.starts_with(|c: char| c.is_ascii_digit()) && (k.ends_with("mb") || k.ends_with("gb"));
    while parts.len() > 1 && parts.last().is_some_and(|p| state(&key(p))) { parts.pop(); }
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else { return false };
    let is = |p: &[&str]| names.contains(&key(p));
    // "YouTube - Wikipedia" and "youtube - Google Search" are about the site.
    is(last) || last.last().is_some_and(|w| squash(w) == names[0]) || is(first) && last.len() > 2 && !key(last).contains("search")
}

/// A search on Amazon stays in the country's shop that is open.
pub fn own_shop(now: &str, url: &str) -> String {
    let shop = host(now);
    let known = shop.strip_prefix("amazon.").is_some_and(|c| ["in", "com", "co.uk", "de", "fr", "it", "es", "ca", "co.jp", "com.au", "com.br", "com.mx", "ae", "sa", "sg", "nl", "se", "pl", "com.tr", "com.be", "ie"].contains(&c));
    match url.strip_prefix("https://www.amazon.com/s?") { Some(q) if known => format!("https://www.{shop}/s?{q}"), _ => url.to_owned() }
}

/// The parts of an address after the host, in small letters.
fn address_parts(a: &str) -> Vec<String> { let a = a.trim().to_lowercase(); a.split_once("://").map_or(a.clone(), |(_, r)| r.to_owned()).split(['/', '?', '#', '&']).skip(1).map(str::to_owned).collect() }

/// A call, or a text that may be half-written.
pub fn busy(now: &str) -> bool {
    let from = host(now);
    ["meet.", "teams.", "zoom."].iter().any(|h| from.starts_with(h) || from.contains(&format!(".{h}"))) || address_parts(now).iter().any(|p| ["new", "edit", "compose", "draft", "checkout"].contains(&p.split('=').next().unwrap_or_default()))
}

/// Whether an address replaces the page in front: in an empty tab, or on the site that is open there.
/// Another site gets its own tab, and so does whatever would end a call or lose a half-written text.
/// shortcut: searches, calls and writing are known by how their addresses look; let the action say it when a site is missed.
pub fn stays(now: &str, url: &str) -> bool {
    let (from, to) = (host(now), host(url));
    let (here, there) = (address_parts(now), address_parts(url));
    if now.trim().is_empty() || ["chrome://newtab", "edge://newtab", "chrome://new-tab-page", "brave://newtab", "about:blank", "about:newtab"].iter().any(|n| now.trim().starts_with(n)) { return true; }
    let search = is_search(url);
    // Maps lives on the same host as the web search.
    let google = |h: &str| h.starts_with("google.");
    if google(&from) && google(&to) { return search && (here.iter().all(String::is_empty) || here.first() == there.first()); }
    from == to && !busy(now) || search && (from == to || from.ends_with("wikipedia.org") && to.ends_with(".wikipedia.org"))
}

pub fn valid_url(u: &str) -> Result<&str> {
    let u = u.trim();
    let l = u.to_ascii_lowercase();
    let host = l.strip_prefix("https://").or_else(|| l.strip_prefix("http://"));
    ensure!(host.is_some_and(|h| !h.is_empty()) && !u.contains(|c: char| c.is_control() || c.is_whitespace() || c == '"'), "only complete http and https links can be opened");
    Ok(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_site_or_an_empty_tab_keeps_the_tab() {
        let find = "https://www.youtube.com/results?search_query=mr%20beast";
        for (now, url) in [("youtube.com/watch?v=1", find), ("https://www.youtube.com/", find), ("google.co.in/search?q=a", "https://www.google.com/search?q=cats"), ("", "https://github.com"), ("chrome://newtab/", find),
            ("amazon.com/dp/1", "https://www.amazon.com/s?k=lamp"), ("wikipedia.org", "https://en.wikipedia.org/w/index.php?search=cat"), ("google.com", "https://www.google.com/search?q=a"),
            ("mail.google.com/mail/u/0/#inbox", "https://mail.google.com/mail/u/0/#search/a"),
            ("https://www.chess.com/home", "https://chess.com/learn"), ("youtube.com", "https://www.youtube.com/watch?v=2")] { assert!(stays(now, url), "{now} {url}"); }
        let shoes = "https://www.amazon.com/s?k=a";
        assert_eq!((own_shop("www.amazon.in/dp/1", shoes), own_shop("amazon.evil.com", shoes)), ("https://www.amazon.in/s?k=a".to_owned(), shoes.to_owned()));
        for (now, url) in [("youtube.com/watch?v=1", "https://www.google.com/search?q=cats"), ("meet.google.com/abc", "https://www.google.com/search?q=a"), ("meet.google.com/abc", "https://meet.google.com/landing"), ("chess.com", "https://lichess.org/learn"),
            ("youtube.com.evil.example", find), ("google.com/maps/dir/a/b", "https://www.google.com/search?q=a"), ("github.com/a/b/issues/new", "https://github.com/elastic/elasticsearch")] { assert!(!stays(now, url), "{now} {url}"); }
    }

    #[test]
    fn a_tab_of_the_site_is_known_by_its_title_and_its_address() {
        let (yt, chess) = ("https://www.youtube.com", "https://www.chess.com/");
        for (title, url) in [("(3) lofi - YouTube", yt), ("YouTube", yt), ("(12) YouTube - Audio playing", yt), ("lofi - YouTube - Memory usage - 312 MB", yt), ("Play Chess Online - Chess.com", chess),
            ("Home / X", "https://x.com"), ("Inbox (3) - me@a.com - Gmail", "https://mail.google.com"), ("My Drive - Google Drive", "https://drive.google.com"), ("(2) WhatsApp", "https://web.whatsapp.com"),
            ("Reddit - The heart of the internet", "https://www.reddit.com"), ("Newest Questions - Stack Overflow", "https://stackoverflow.com"), ("Shop online at Amazon.co.uk", "https://www.amazon.co.uk"), ("Google", "https://www.google.com")] { assert!(titled(title, url), "{title}"); }
        for (title, url) in [("youtube - Google Search", yt), ("YouTube - Wikipedia", yt), ("YouTube Music", yt), ("How YouTube works", yt), ("Chess - Lichess", chess), ("cats - Google Search", "https://www.google.com"),
            ("Google", "https://docs.google.com"), ("", yt), ("- -", yt), ("New Tab", "https://localhost")] { assert!(!titled(title, url), "{title}"); }
        assert!(["https://a.com", "https://a.com/", "a.com"].iter().all(|u| front_page(u)));
        assert!(!["https://a.com/b", "https://a.com?q=1", "https://a.com/#x"].iter().any(|u| front_page(u)));
        assert!(on_site("youtube.com/watch?v=1", yt) && !on_site("youtube.com.evil.example", yt) && !on_site("google.com/search?q=youtube", yt));
        assert!(on_site("google.com", "https://www.google.com") && !on_site("google.com/maps", "https://www.google.com"));
    }

    #[test]
    fn a_link_goes_to_the_tab_used_last_that_has_it() {
        let tabs = [("https://www.canva.com/design/2", false), ("https://mail.google.com/mail/u/0/#inbox", false), ("https://www.canva.com/", false), ("https://a.example/x?id=1", false), ("https://canva.com.evil.example/", false), ("https://docs.google.com/document/d/1/edit", true)];
        let pick = |url: &str| pick_tab(tabs.iter().copied(), url);
        assert_eq!((pick("https://www.canva.com"), pick("https://mail.google.com"), pick("http://a.example/x?id=1")), (Some(0), Some(1), Some(3)));
        for url in ["https://www.youtube.com", "https://a.example/x?id=2", "https://a.example/y", "https://www.canva.com#", "https://docs.google.com", "https://docs.google.com/document/d/1/edit"] { assert_eq!(pick(url), None, "{url}"); }
    }

    #[test]
    fn a_search_goes_on_in_a_tab_with_results_of_the_same_site() {
        let pick = |tabs: &[&str], url: &str| pick_tab(tabs.iter().map(|t| (*t, false)), url);
        let (lamp, cats, mail) = ("https://www.amazon.com/s?k=lamp", "https://www.google.com/search?q=cats", "https://mail.google.com/mail/u/0/#search/rent");
        for (now, url) in [("https://www.amazon.in/s?k=shoes&ref=nb_sb", lamp), ("https://www.amazon.in/", lamp), ("https://www.youtube.com/results?search_query=a", "https://www.youtube.com/results?search_query=b"), ("https://www.google.com/search?q=dogs", cats),
            ("https://www.google.com/", cats), ("https://mail.google.com/mail/u/0/#search/bill", mail), ("https://open.spotify.com/search/a", "https://open.spotify.com/search/b")] { assert_eq!(pick(&["https://x.com/home", now], url), Some(1), "{now}"); }
        for (now, url) in [("https://www.amazon.in/Lamp/dp/B01?keywords=shoes", lamp), ("https://www.amazon.in/gp/cart/view.html?k=1", lamp), ("https://www.youtube.com/watch?v=1", "https://www.youtube.com/results?search_query=b"),
            ("https://www.google.com/maps/search/cafe", cats), ("https://mail.google.com/mail/u/0/#inbox", mail), ("https://mail.google.com/mail/u/0/#search/bill/FMfcgz", mail), ("https://docs.google.com/document/d/1/edit?q=a", cats),
            ("https://amazon.evil.example/s?k=a", lamp), ("https://www.amazon.in/s?k=shoes", "https://www.amazon.com/s?k=lamp#"), ("https://www.amazon.in/s?k=shoes", "https://www.amazon.com/dp/B02")] { assert_eq!(pick(&[now], url), None, "{now}"); }
        assert_eq!(pick(&["https://www.amazon.in/dp/1", "https://www.amazon.in/s?k=a", "https://www.amazon.in/s?k=b"], lamp), Some(1), "the one used last");
    }

    #[test]
    fn only_plain_web_links() {
        assert!(valid_url(" HTTPS://example.com/a?b=c ").is_ok());
        for bad in ["file:///c:/x", "https://", "https://a.com/ --flag", "javascript:1", "https://a\"b", "example.com"] { assert!(valid_url(bad).is_err(), "{bad}"); }
    }
}
