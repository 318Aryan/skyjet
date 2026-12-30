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

#[cfg(test)]
mod tests {
    use super::*;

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
