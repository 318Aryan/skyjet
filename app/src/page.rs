//! Requests about the page in front that are clear from what stands on it: "play the first video", "show the cheapest first".
use crate::runtime::{site, spoken_words};
use skyfall_core::UiElement;

const VERBS: &[&str] = &["play", "open", "watch", "start", "click", "chalao", "chala", "kholo", "khol", "karo", "do", "lagao", "laga", "चलाओ", "चला", "खोलो", "खोल", "करो", "दो", "लगाओ"];
const ORDER: [&[&str]; 3] = [&["first", "top", "1st", "pehla", "pehli", "pahla", "pahli", "पहला", "पहली"], &["second", "2nd", "dusra", "dusri", "doosra", "doosri", "दूसरा", "दूसरी"], &["third", "3rd", "teesra", "teesri", "tisra", "तीसरा", "तीसरी"]];
const THING: &[&str] = &["video", "one", "result", "wala", "wali", "वीडियो", "वाला", "वाली"];
const SMALL: &[&str] = &["the", "on", "please", "zara", "ko"];

/// Which video of a list is asked for, counted from 0. Any word beyond that, such as a topic, is for the AI.
fn which(words: &[String]) -> Option<usize> {
    let is = |list: &[&str], w: &String| list.contains(&w.as_str());
    if !words.iter().all(|w| is(SMALL, w) || is(VERBS, w) || is(THING, w) || ORDER.iter().any(|o| is(o, w))) || !words.iter().any(|w| is(VERBS, w)) || !words.iter().any(|w| is(THING, w)) { return None; }
    let mut asked = words.iter().filter_map(|w| ORDER.iter().position(|o| is(o, w)));
    asked.next().filter(|_| asked.next().is_none())
}

/// YouTube ends the name of a video's link with how long it is: "Ocean Waves 11 hours, 54 minutes".
fn is_video(e: &UiElement) -> bool {
    let w = spoken_words(&e.name);
    e.enabled && e.role == "link" && matches!(w.as_slice(), [_, .., n, unit] if n.parse::<u32>().is_ok() && ["second", "seconds", "minute", "minutes", "hour", "hours"].contains(&unit.as_str()))
}

/// The link of "the first video" among the results of a YouTube search.
pub fn video<'a>(text: &str, address: &str, page: &'a [UiElement]) -> Option<&'a UiElement> {
    let n = which(&spoken_words(text))?;
    // An advertisement looks like a result, so then the AI chooses.
    if site(address) != "youtube.com" || !address.contains("/results?") || page.iter().any(|e| spoken_words(&e.name).first().is_some_and(|w| w == "sponsored")) { return None; }
    let mut videos: Vec<&UiElement> = Vec::new();
    for e in page.iter().filter(|e| is_video(e)) { if !videos.iter().any(|v| v.name == e.name) { videos.push(e); } }
    videos.get(n).copied()
}

/// Whether the words can mean one of these, so that the page is only read then.
pub fn asked(text: &str) -> bool { which(&spoken_words(text)).is_some() || by_price(text) }

fn by_price(text: &str) -> bool {
    let said = spoken_words(text);
    let said: Vec<&str> = said.iter().map(String::as_str).filter(|w| !["the", "please", "me", "show", "to", "by", "it", "them", "these", "zara", "ones", "one"].contains(w)).collect();
    ["cheapest first", "sort price", "sort lowest price", "sort price low high", "price low high", "lowest price first", "sort cheapest first", "sort cheapest", "sabse sasta pehle dikhao", "sabse saste pehle dikhao", "saste wale pehle dikhao", "sasta pehle dikhao", "सबसे सस्ता पहले दिखाओ", "सस्ता पहले दिखाओ"]
        .contains(&said.join(" ").as_str())
}

/// The address of the same search, sorted by price. Filters stay.
pub fn cheapest_first(text: &str, address: &str) -> Option<String> {
    if !by_price(text) { return None; }
    let shop = site(address);
    let (start, key, value) = if shop.starts_with("amazon.") { ("/s?", "s", "price-asc-rank") } else if shop == "flipkart.com" { ("/search?", "sort", "price_asc") } else { return None };
    let (_, rest) = address.split_once(start)?;
    let kept: Vec<&str> = rest.split('#').next()?.split('&').filter(|p| !p.is_empty() && !["page", "ref", "qid", key].contains(&p.split('=').next().unwrap_or_default())).collect();
    if !kept.iter().any(|p| p.starts_with("k=") || p.starts_with("q=")) { return None; }
    Some(format!("https://www.{shop}{start}{}&{key}={value}", kept.join("&").replace(' ', "+")))
}

/// Something for sale in a list of results. `link` is short, so that it costs the AI few words to open.
#[derive(Debug, PartialEq)]
pub struct Product { pub name: String, pub price: f64, pub shown: String, pub link: String, pub ad: bool }

/// "₹2,499 M.R.P: ₹4,999" -> 2499 and "₹2,499". The first is what is to be paid.
/// shortcut: only where the currency stands first; for "12,99 €" the decimal comma would have to be known too.
fn price(text: &str) -> Option<(f64, String)> {
    let t = text.trim_start();
    let mark = ["₹", "$", "£", "Rs. ", "Rs.", "Rs "].into_iter().find(|m| t.starts_with(m))?;
    let number: String = t[mark.len()..].chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.')).collect();
    let number = number.trim_end_matches(['.', ',']);
    Some((number.replace(',', "").parse().ok()?, format!("{mark}{number}")))
}

/// Which product a link of a shop leads to, as a short address, and whether it is an advertisement.
fn product(address: &str) -> Option<(String, bool)> {
    let plain = address.replace("%2F", "/");
    let (host, rest) = plain.split_once("://")?.1.split_once('/')?;
    // Amazon counts the click on an advertisement at an address of its own.
    let (ad, host) = (rest.starts_with("sspa/") || host.starts_with("sponsored-ads."), host.replace("sponsored-ads.", "www."));
    if let Some((_, after)) = rest.split_once("dp/").filter(|_| host.contains("amazon.")) {
        let id: String = after.chars().take_while(char::is_ascii_alphanumeric).collect();
        return (id.len() == 10).then(|| (format!("https://{host}/dp/{id}"), ad));
    }
    // Where it leads is hidden, so it stays what it is.
    if ad { return Some((address.into(), true)); }
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let id = query.split('&').find(|p| p.starts_with("pid=")).filter(|_| host.ends_with("flipkart.com")).map(|p| format!("?{p}")).unwrap_or_default();
    (path.len() > 3).then(|| (format!("https://{host}/{path}{id}"), false))
}

/// The products of a page of results, cheapest first: a shop links picture, name and price of each to the same address.
pub fn products(links: &[(String, String)]) -> Vec<Product> {
    let mut out: Vec<Product> = vec![];
    for (text, address) in links {
        let Some((link, ad)) = product(address) else { continue };
        let at = out.iter().position(|p| p.link == link).unwrap_or_else(|| { out.push(Product { name: String::new(), price: 0.0, shown: String::new(), link, ad }); out.len() - 1 });
        let p = &mut out[at];
        match price(text) {
            Some((price, shown)) if p.shown.is_empty() => (p.price, p.shown) = (price, shown),
            None if text.len() > p.name.len() => p.name = text.trim().into(),
            _ => {}
        }
    }
    out.retain(|p| !p.shown.is_empty() && p.name.chars().count() > 8);
    out.sort_by(|a, b| a.price.total_cmp(&b.price));
    out
}

/// Whether the name has every word that was searched for. Sorted by price, shops put wired mice before the first wireless one.
pub fn named_so(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query.to_lowercase().split(|c: char| !c.is_alphanumeric()).all(|w| name.contains(w.strip_suffix('s').unwrap_or(w)))
}

/// The shop's own search, cheapest first. `front` is the address of the page in front, `amazon` the one of the user's country.
pub fn search_shop(query: &str, front: &str, amazon: &str, least: Option<u32>, most: Option<u32>) -> String {
    let shop = site(front);
    let words = query.split_whitespace().map(|w| w.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' { char::from(b).to_string() } else { format!("%{b:02X}") }).collect::<String>()).collect::<Vec<_>>().join("+");
    if shop == "flipkart.com" {
        let limit = |end: &str, v: Option<u32>, none: &str| format!("&p%5B%5D=facets.price_range.{end}%3D{}", v.map_or(none.into(), |v| v.to_string()));
        let limits = if least.or(most).is_some() { limit("from", least, "Min") + &limit("to", most, "Max") } else { String::new() };
        return format!("https://www.flipkart.com/search?q={words}&sort=price_asc{limits}");
    }
    let limit = |name: &str, v: Option<u32>| v.map(|v| format!("&{name}={v}")).unwrap_or_default();
    format!("https://www.{}/s?k={words}&s=price-asc-rank{}{}", if shop.starts_with("amazon.") { &shop } else { amazon }, limit("low-price", least), limit("high-price", most))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wired_mouse_is_no_wireless_one() {
        assert!(named_so("HP 150 Wireless Optical Mouse", "wireless mouse") && named_so("Over-Ear Headphone", "over ear headphones") && named_so("Anything", ""));
        assert!(!named_so("Zeb wired USB mouse", "wireless mouse"));
    }
    #[test]
    fn a_page_of_results_becomes_one_list_with_the_cheapest_first() {
        let l = |text: &str, to: &str| (text.to_string(), to.to_string());
        let a = "https://www.amazon.in/Nova-Dryer/dp/B0B76KY9KG/ref=sr_1_2?dib=eyJ2";
        let f = "https://www.flipkart.com/chbao-mini/p/itm85306e9f3d9ac?pid=HDRHG74RHF8Z3RXB&lid=LST&q=x";
        let ad = "https://www.amazon.in/sspa/click?ie=UTF8&url=%2FSome-Dryer%2Fdp%2FB000000001%2Fref%3D";
        let got = products(&[l("Skip to", "https://www.amazon.in/s"), l("Nova Hair Dryer 1400 Watts", a), l("3 ratings", a), l("₹1,597 List: ₹2,094", a), l("₹999 one more offer", a), l("Some Dryer, Pink", ad), l("₹1,200.50", ad),
            l("Another Dryer, Red", "https://sponsored-ads.amazon.in/clk?p=eAH&url=https://www.amazon.in%2FAnother%2Fdp%2FB000000003%2Fref"), l("₹2,999", "https://sponsored-ads.amazon.in/clk?p=eAH&url=https://www.amazon.in%2FAnother%2Fdp%2FB000000003%2Fref"),
            l("CHBAO Mini Foldable", f), l("₹253₹1,59984% off", f), l("No price here", "https://www.amazon.in/dp/B000000002"), l("stars", "javascript:void(0)")]);
        let row = |name: &str, price, shown: &str, link: &str, ad| Product { name: name.into(), price, shown: shown.into(), link: link.into(), ad };
        assert_eq!(got, [row("CHBAO Mini Foldable", 253.0, "₹253", "https://www.flipkart.com/chbao-mini/p/itm85306e9f3d9ac?pid=HDRHG74RHF8Z3RXB", false),
            row("Some Dryer, Pink", 1200.5, "₹1,200.50", "https://www.amazon.in/dp/B000000001", true), row("Nova Hair Dryer 1400 Watts", 1597.0, "₹1,597", "https://www.amazon.in/dp/B0B76KY9KG", false),
            row("Another Dryer, Red", 2999.0, "₹2,999", "https://www.amazon.in/dp/B000000003", true)]);
    }

    #[test]
    fn a_shop_is_searched_where_the_user_is() {
        let at = |front: &str, least| search_shop("wireless hair dryer & comb", front, "amazon.in", least, None);
        assert_eq!(at("youtube.com", None), "https://www.amazon.in/s?k=wireless+hair+dryer+%26+comb&s=price-asc-rank");
        assert_eq!(at("https://www.amazon.de/dp/x", Some(500)), "https://www.amazon.de/s?k=wireless+hair+dryer+%26+comb&s=price-asc-rank&low-price=500");
        assert!(at("flipkart.com/search?q=x", Some(500)).ends_with("&sort=price_asc&p%5B%5D=facets.price_range.from%3D500&p%5B%5D=facets.price_range.to%3DMax"));
    }

    #[test]
    fn the_first_video_is_the_first_result_with_a_length() {
        let el = |id, role: &str, name: &str| UiElement { id, role: role.into(), name: name.into(), enabled: true, ..Default::default() };
        let mut page = vec![el(1, "link", "YouTube Home"), el(2, "button", "Filters"), el(3, "link", "Waves short - play Short"), el(4, "link", "Ocean Waves 11 hours, 54 minutes"), el(5, "link", "Ocean Waves 11 hours, 54 minutes"), el(6, "link", "Some Channel"), el(7, "link", "Rain 3 minutes, 4 seconds")];
        let results = "youtube.com/results?search_query=waves";
        let on = |text: &str, address: &str, page: &[UiElement]| video(text, address, page).map(|e| e.id);
        for text in ["play the first video", "pehla video chalao", "open the first one", "first video play karo", "पहला वीडियो चलाओ", "Open the top result."] { assert_eq!(on(text, results, &page), Some(4), "{text}"); }
        assert_eq!((on("dusra video chalao", results, &page), on("play the third video", results, &page)), (Some(7), None));
        for text in ["play the first video about rain", "play the first song", "play a video", "first video", "play the first and second video", "do not play the first video", "download the first video", "open the first link"] { assert_eq!(on(text, results, &page), None, "{text}"); }
        for address in ["youtube.com", "youtube.com/watch?v=x", "evil.example/results?youtube.com"] { assert_eq!(on("play the first video", address, &page), None, "{address}"); }
        page.push(el(8, "text", "Sponsored"));
        assert_eq!(on("play the first video", results, &page), None);
    }

    #[test]
    fn a_search_in_a_shop_is_sorted_where_it_is() {
        let at = |text: &str, a: &str| cheapest_first(text, a);
        for text in ["show the cheapest first", "sort by price", "sort by price low to high", "cheapest first please", "sabse sasta pehle dikhao", "सबसे सस्ता पहले दिखाओ"] {
            assert_eq!(at(text, "amazon.in/s?k=a+phone+stand&rh=p_72%3A1&page=3&ref=nb_sb&s=review-rank").as_deref(), Some("https://www.amazon.in/s?k=a+phone+stand&rh=p_72%3A1&s=price-asc-rank"), "{text}");
        }
        assert_eq!(at("sort by price", "https://www.flipkart.com/search?q=shoes").as_deref(), Some("https://www.flipkart.com/search?q=shoes&sort=price_asc"));
        for a in ["amazon.in", "amazon.in/dp/B0HP28XSZ9", "ebay.com/sch/i.html?_nkw=x", "amazon.in/s?rh=x", "amazon.evil.example/s?x=1"] { assert_eq!(at("sort by price", a), None, "{a}"); }
        for text in ["buy the cheapest", "open the cheapest first", "which is the cheapest", "sort by price high to low", "sort by reviews", "show the cheapest first and buy it", "do not sort by price"] { assert_eq!(at(text, "amazon.in/s?k=x"), None, "{text}"); }
    }
}
