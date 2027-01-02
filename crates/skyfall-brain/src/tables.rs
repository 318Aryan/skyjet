//! Everything the resolver knows by heart. Adding a phrase or a site here needs no code.
use skyfall_core::{Control, MediaOp, Mode, VolumeOp, WindowOp};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Key(&'static str), Media(MediaOp), Vol(VolumeOp), Win(WindowOp), Ctl(Control), Previous,
    /// Wheel notches, down is positive.
    Scroll(i32),
    Again, More, Less, Other, UndoVolume, Undo, Noise,
    /// The page or window before this one.
    Back,
    /// A key of the YouTube player. Elsewhere the second one, if there is any.
    Video(&'static str, Option<&'static str>),
    /// Zooms, but where text is written its letters are meant.
    Letters(&'static str),
    /// A key that means this only in these programs. Elsewhere the AI looks.
    In(&'static str, &'static [&'static str]),
    /// A key of PowerPoint, and whether the show has to be running for it.
    Slides(&'static str, bool),
    /// "I don't like that": undoes what was just done, and is only talk when nothing was.
    Regret,
    KeepScrolling,
    /// Looks like a local command but is not one. Keeps the classifier from guessing.
    Claude,
}
use Do::*;

/// Exact phrases, and the examples the Tier 2 classifier generalises from. `|` separates phrasings.
/// "the", "a", "an", "my" and "please" are ignored on both sides.
pub const PHRASES: &[(&str, Do)] = &[
    ("stop|stop it|stop that|stop now|stop everything|cancel|cancel that|cancel it|cancel this|abort|halt|never mind|nevermind|forget it|leave it|kuch mat karo|kuch mat karna|enough|no stop|wait stop|cancelled that|canceled that|band karo|roko|roko ruko|ruko roko|juco|bas|bas karo|ruko|no ruko|nahi ruko|nahi roko|arre ruko|are ruko|nahi stop|arre stop|wait wait stop|no wait stop|no cancel|no cancel that|rehne do|rehne dijiye|jaane do|chhodo|chodo", Ctl(Control::Stop)),
    ("pause|wait|hold on|hang on|wait a second|wait a minute|wait a moment|one second|one moment|just a second|ek minute|ek second", Ctl(Control::Pause)),
    ("continue|resume|keep going|carry on|go on|proceed|jaari rakho|chalu rakho|aage badho", Ctl(Control::Resume)),
    ("yes|yeah|yep|yup|yes please|yes do it|do it|go ahead|yes go ahead|yeah go ahead|sure|sure go ahead|confirm|approve|approved|allow it|haan|han|haan karo|haan kar do|theek hai karo", Ctl(Control::Approve)),
    ("no|nope|nah|not now|not now please|abhi nahi|abhi nahin|no thanks|no thank you|deny|reject|dont|dont do it|dont do that|do not do that|do not do it|no dont|nahi|nahin|mat karo|nahi mat karo", Ctl(Control::Deny)),
    ("stop listening|stop hearing me|mic off|turn off microphone|turn microphone off|sunna band karo", Ctl(Control::StopListening)),
    ("that was wrong|that is wrong|thats wrong|this is wrong|you got that wrong|you got it wrong|you did it wrong|you did that wrong|you heard me wrong|you heard that wrong|thats not what i said|that is not what i said|galat|galat hai|ye galat hai|yeh galat hai|galat kiya|ye galat kiya|galat tha|galat suna", Ctl(Control::Wrong)),
    ("ask mode|switch to ask mode|go to ask mode|go into ask mode|enter ask mode", Ctl(Control::Mode(Mode::Ask))),
    ("guide mode|switch to guide mode|go to guide mode|go into guide mode|enter guide mode", Ctl(Control::Mode(Mode::Guide))),
    ("execute mode|switch to execute mode|go to execute mode|go into execute mode|enter execute mode", Ctl(Control::Mode(Mode::Execute))),
    ("thanks|thank you|thank you so much|thanks lot|bye|ok|okay|hello|hi|hey|you|so|and|nothing|nothing else|its nothing|kuch nahi|theek hai|haan theek hai|accha|shukriya|hey skyjet|hey sky jet|skyjet|sky jet|hey skyfall|skyfall", Noise),

    ("again|do that again|do it again|repeat|repeat that|once more|one more time|same again|phir se|phir se karo", Again),
    ("little more|bit more|more|some more|even more|aur|aur thoda|thoda aur|aur karo", More),
    ("little less|bit less|less|not so much|too much", Less),
    ("other one|no other one|other window|not that one other one|dusra wala", Other),
    ("undo volume change|undo that volume change|undo volume|put volume back|restore volume|change volume back", UndoVolume),
    ("no i dont like that|i dont like that|no i dont like it|i dont like it|no i dont want that|i dont want that|no i didnt want that|i didnt want that|thats not what i wanted|no thats not what i wanted|thats not what i meant|no thats not what i meant|no undo that|no undo it|no go back|change it back|change that back|revert that|wapas karo", Regret),
    ("undo|undo that|undo it|undo this|undo last change|take that back", Undo),

    ("turn it up|turn music up|turn up music|turn music up bit|turn up music bit|turn up music little|louder|make it louder|sound louder|speak up|i cant hear anything|i cant hear it|i can barely hear it|i can barely hear this|its too quiet|this is too quiet|its too low|its so quiet|bump it up|sunai nahi de raha", Vol(VolumeOp::Up(10))),
    ("turn it down|turn music down|turn down music|turn music down bit|turn down music bit|turn down music little|turn that down|quieter|softer|make it quieter|make it softer|its too loud|this is too loud|this is way too loud|its way too loud|thats too loud|its so loud|too loud|too noisy|its bit too loud|its little too loud|its hurting my ears|bahut tez hai", Vol(VolumeOp::Down(10))),
    ("mute|mute laptop|mute pc|mute it|mute this|mute that|mute sound|mute audio|mute volume|mute everything|mute computer|silence|shut sound off|kill sound|turn off sound|turn sound off|turn off audio|cut sound|mute karo", Vol(VolumeOp::Mute)),
    ("unmute|unmute computer|unmute laptop|unmute pc|unmute it|unmute sound|unmute audio|turn sound back on|turn sound on|turn on sound|turn audio back on|sound on|bring sound back|unmute karo|awaaz kholo|sound kholo|awaaz wapas lao", Vol(VolumeOp::Unmute)),

    ("next song|next track|play next song|play next track|next video|play next video|skip|skip this|skip song|skip this song|skip track|skip this track|skip to next song|i dont like this song|change song|agla song|song badlo|go to next song|go to next track|skip to next one|next one|play next one|move on to next song|move on to next track", Media(MediaOp::Next)),
    ("previous song|go back one song|back one song|previous track|last song|play previous song|play previous track|go back to previous song|go back song|play last song|previous video|go to previous song|go back to previous track|go back to last song|go back to last track", Media(MediaOp::Previous)),
    ("pause music|pause that song|pause that music|pause that video|hit pause|pause song|pause video|pause this song|pause this video|pause playback|pause audio|pause media|hold music|pause movie", Media(MediaOp::Pause)),
    ("play|chalao|video chalao|play karo|hit play|keep playing|keep playing music|play music|play song|play video|resume music|resume song|resume video|resume playback|unpause|unpause music|unpause video|continue music|continue video|continue playing|start music|song chalao|start music again|start song again|play music again", Media(MediaOp::Play)),
    ("play pause|toggle playback", Media(MediaOp::PlayPause)),
    ("stop music|stop song|stop video|stop playback|stop playing|stop playing music|turn off music|turn music off", Media(MediaOp::Stop)),

    ("copy|copy that|copy this|copy it|copy selection|copy selected text|copy text|copy karo", Key("ctrl+c")),
    ("paste|paste it|paste that|paste this|paste here|paste it here|paste karo", Key("ctrl+v")),
    ("cut|cut this|cut that|cut it|cut selection|cut selected text", Key("ctrl+x")),
    ("redo|redo that|redo it", Key("ctrl+y")),
    // Enter alone would send a message in a chat.
    ("new line|next line|start new line|nayi line", Key("shift+enter")),
    ("save|save this|save it|save that|save file|save this file|save document|save this document|save my work|save karo", Key("ctrl+s")),
    ("select all|select everything|select all text|highlight everything|select all karo|sab select karo|sab kuch select karo|saara text select karo|poora text select karo|सब सेलेक्ट करो|सब कुछ सेलेक्ट करो", Key("ctrl+a")),
    ("find on page|find in page|find on this page|search this page|open find bar", Key("ctrl+f")),
    ("take screenshot|screenshot|capture screenshot|capture screen|take screen shot|take picture of screen|screenshot lo|grab screenshot|take screenshot of screen", Key("win+printscreen")),
    ("show desktop|take me to desktop|show me desktop|go to desktop|minimize everything|minimize all windows|minimize all|hide all windows|hide everything|get everything out of way", Key("win+d")),
    ("open task manager|show task manager", Key("ctrl+shift+escape")),
    ("task view|show all windows|show all my windows|show open windows", Key("win+tab")),
    ("new tab|open me new tab|open one more tab|make new tab|open new tab|open tab|open another tab|open up new tab|naya tab kholo|ek naya tab kholo|naya tab", Key("ctrl+t")),
    ("new window|open new window|open another window", Key("ctrl+n")),
    ("close tab|close out this tab|close out tab|kill this tab|kill tab|close this tab|close current tab|shut this tab|close that tab|get rid of this tab|im done with this tab|tab band karo|close tab karo", Key("ctrl+w")),
    ("next tab|move over to next tab|switch over to next tab|go over to next tab|go to next tab|take me to next tab|go one tab forward|one tab forward|switch to next tab|move to next tab|one tab over|next tab karo", Key("ctrl+tab")),
    ("previous tab|go to previous tab|take me to previous tab|go one tab back|one tab back|go back one tab|back one tab|switch to previous tab|last tab|go back tab|move to previous tab", Key("ctrl+shift+tab")),
    ("reopen tab|reopen closed tab|reopen last tab|reopen last closed tab|restore tab|restore closed tab|bring back tab|bring back that tab|bring back closed tab|bring back tab i closed|bring back last tab|undo close tab|reopen tab i closed|open tab i closed|bring back last tab i closed|open last closed tab|open closed tab again|i closed that tab by mistake", Key("ctrl+shift+t")),
    ("go back|back|take me back|peeche jao|wapas jao", Back),
    ("go back page|go back one page|previous page|page back|back page|go back to previous page|go back to last page|take me back to previous page|take me back to last page", Key("alt+left")),
    ("go forward|forward|go forward page|forward page|go forward one page", Key("alt+right")),
    ("refresh|refresh page|give this page refresh|give page refresh|refresh this page|refresh this|refresh it|reload|reload page|reload this page|refresh karo", Key("f5")),
    ("make text bigger|make text larger", Letters("ctrl+plus")),
    ("make text smaller", Letters("ctrl+minus")),
    ("zoom in|make everything larger|zoom in on this page|zoom in on page|make everything bigger|zoom in bit|zoom in little", Key("ctrl+plus")),
    ("zoom out|zoom out on this page|make everything smaller|zoom out bit|zoom out little", Key("ctrl+minus")),
    ("reset zoom|reset zoom level|zoom back to hundred percent|zoom to hundred percent|zoom back to 100 percent|zoom to 100 percent|set zoom to 100 percent|normal zoom|zoom back to normal", Key("ctrl+0")),
    ("full screen|make it full screen|make this full screen|go full screen|fullscreen|enter full screen|full screen karo|video bada karo|video full screen karo|make video full screen|make video bigger", Video("f", Some("f11"))),
    ("exit full screen|leave full screen|full screen hatao|full screen band karo|video chhota karo|make video smaller", Video("escape", Some("f11"))),
    ("skip 10 seconds|skip ten seconds|skip ahead|skip forward|skip ahead 10 seconds|skip forward 10 seconds|go forward 10 seconds|go ahead 10 seconds|forward 10 seconds|jump ahead|thoda aage karo|aage karo|aage badhao|video aage karo|thoda aage", Video("l", None)),
    ("go back 10 seconds|skip back|skip back 10 seconds|rewind|rewind 10 seconds|rewind little|thoda peeche karo|peeche karo|video peeche karo", Video("j", None)),
    ("sabse upar jao|sabse upar|scroll to top|go back to top|take me to top|scroll back to top|scroll to very top|go to top|go to top of page|scroll all way up|scroll all way to top|scroll all way back up|go all way to top|go all way to top of page|scroll all way to top of page|go all way up|top of page|back to top", Key("ctrl+home")),
    ("sabse neeche jao|sabse neeche|scroll to bottom|take me to bottom|scroll to end of page|go to end of page|scroll to very bottom|go to bottom|go to bottom of page|scroll all way down|scroll all way to bottom|scroll all way down to bottom|go all way to bottom|go all way to bottom of page|scroll all way to bottom of page|go all way down|bottom of page|scroll to end", Key("ctrl+end")),

    ("keep scrolling|continue scrolling|scroll more|scroll some more|scroll again|scroll further|keep on scrolling", KeepScrolling),
    ("go down|thoda neeche|thoda neeche jao|page down|go down little|move down|down karo|show me more of page|see whats below", Scroll(5)),
    ("go up|thoda upar|upar jao|thoda upar jao|page up|go up little|move up page|up karo|see whats above", Scroll(-5)),

    ("previous window|switch to previous window|go back to previous window|go back to last window|last window|switch back|switch windows|switch window|alt tab|go to previous window|go back to previous thing|go back to last thing|go back to what i was doing|take me back to what i was doing|back to where i was|back to previous app|take me back to previous window|take me back to last window|switch to last app", Previous),
    ("minimize|minimize this one|minimize it|minimize this|minimize that|minimize window|minimize this window|minimize current window|hide this|hide this window|hide window|hide it|get this out of way|get this out of my way|get this window out of way|move this out of way|put this away|chhota karo|chhoti karo|window chhota karo|window chhoti karo", Win(WindowOp::Minimize)),
    ("maximize|maximize this one|maximize it|maximize this|maximize window|maximize this window|make this full size|make this bigger|make window bigger|make it full size|make this window full size|make this window full screen|fill screen with this|bada karo", Win(WindowOp::Maximize)),
    // "laga do" and "chala do" are one word by now.
    ("left side pe chalao|left side par chalao|left side me chalao|left side mein chalao|left me chalao|left mein chalao|isko left side pe chalao|ise left side pe chalao|ise left side me chalao|window ko left side pe chalao|window ko left me chalao|left side pe karo|left side me karo|isko left side me karo|left taraf chalao|left side le jao|baayi taraf chalao|बाईं तरफ chalao|लेफ्ट साइड पे chalao|लेफ्ट साइड में chalao", Win(WindowOp::SnapLeft)),
    ("right side pe chalao|right side par chalao|right side me chalao|right side mein chalao|right me chalao|right mein chalao|isko right side pe chalao|ise right side pe chalao|ise right side me chalao|window ko right side pe chalao|window ko right me chalao|right side pe karo|right side me karo|isko right side me karo|right taraf chalao|right side le jao|daayi taraf chalao|दाईं तरफ chalao|राइट साइड पे chalao|राइट साइड में chalao", Win(WindowOp::SnapRight)),
    ("restore window|restore this window|unmaximize|unmaximize this|make window normal size", Win(WindowOp::Restore)),
    ("close window|close this|close this window|close it|close that|close current window|close this app|close this program|close app|quit this app|exit this app|im done with this window|isko band karo|ise band karo|yeh band karo|ye window band karo|window band karo", Win(WindowOp::Close)),

    ("new slide|add new slide|add slide|insert new slide|insert slide|make new slide|create new slide|nayi slide banao|ek nayi slide banao|nayi slide add karo|ek slide add karo|नई स्लाइड बनाओ", Slides("ctrl+m", false)),
    ("start slideshow|start slide show|play slideshow|begin slideshow|run slideshow|start presentation|present this|slideshow kholo|slide show kholo|slideshow chalao|slideshow shuru karo|स्लाइड शो शुरू करो", Slides("f5", false)),
    ("end slideshow|end slide show|stop slideshow|exit slideshow|close slideshow|leave slideshow|end presentation|slideshow band karo|slide show band karo|slideshow khatam karo|स्लाइड शो बंद करो", Slides("escape", true)),
    ("go up one folder|go one folder up|up one folder|one folder up|go up one level|go to parent folder|open parent folder|parent folder|ek folder upar jao|ek folder upar|upar wale folder me jao|upar wale folder mein jao|एक फोल्डर ऊपर जाओ", In("alt+up", &["explorer"])),
    ("large icons|show files as large icons|show as large icons|show large icons|large icons view|switch to large icons|change view to large icons|files ko large icons me dikhao|large icons me dikhao|large icons dikhao|बड़े आइकन दिखाओ", In("ctrl+shift+2", &["explorer"])),
    ("details view|back to details view|go back to details view|switch to details view|change view to details|show details view|show files as list with details|show file details|details me dikhao|details view me dikhao|details view karo", In("ctrl+shift+6", &["explorer"])),
    ("new file|make new file|create new file|open new file|start new file|nayi file banao|ek nayi file banao|nayi file kholo|नई फाइल बनाओ", In("ctrl+n", EDITORS)),
    ("comment out this line|comment this line out|comment this line|comment out line|uncomment this line|is line ko comment karo|ye line comment karo|yeh line comment karo|इस लाइन को कमेंट करो", In("ctrl+/", EDITORS)),

    ("mute tab|mute this tab|unmute tab|unmute this tab|mute microphone|mute mic|close all tabs|close other tabs|close all windows|close everything|turn it off|turn it on|turn this off|save as|save all|save this as|\
      copy everything on page|play something|play something else|move this|open this|open it|open that|show me|go home|make it work|undo everything|take me home|select this|cut video|pause download", Claude),
];

/// A search that begins like this is a question, and names in it are part of it.
pub const ASKING: &[&str] = &["how", "what", "why", "when", "where", "who", "which"];
pub const LOOKING: &[&str] = &["search", "google", "look", "find"];
pub const ON_DISK: &[&str] = &["files", "computer", "documents", "pc", "laptop", "folders"];
pub const ON_THE_WEB: &[&str] = &["web", "internet", "online", "google"];
pub const EDITORS: &[&str] = &["code", "cursor", "windsurf"];
/// Said to be written, these are the text itself. Anything else after "write" may be a topic.
pub const SET_TEXT: &[&str] = &["good morning", "good afternoon", "good evening", "good night", "hello", "hello world", "hi", "hi there", "hello there", "thank you", "thank you so much", "thank you very much", "thanks", "thanks a lot",
    "sorry", "welcome", "you are welcome", "youre welcome", "happy birthday", "happy new year", "congratulations", "best regards", "kind regards", "regards", "see you soon", "see you tomorrow", "namaste", "dhanyavaad", "dhanyavad", "shukriya", "shubh ratri", "suprabhat", "yes", "no", "ok", "okay"];
/// What stands on a page only in other words, so looking for the word itself finds nothing.
pub const NOT_A_WORD: &[&str] = &["the", "a", "an", "all", "any", "every", "some", "something", "anything", "everything", "error", "errors", "mistake", "mistakes", "typo", "typos", "bug", "bugs", "answer", "answers", "price", "prices", "cheapest", "cheaper", "best", "biggest",
    "my", "his", "her", "their", "our", "me", "out", "how", "what", "where", "which", "who", "when", "why", "if", "whether", "similar", "more", "other", "another", "matching", "it", "this", "that", "these", "those", "first", "second", "third", "last", "next", "login", "signup"];

/// "On the page I am on", before and after what to search for.
pub const HERE_FIRST: &[&str] = &["is site me", "is site mein", "is site par", "is site pe", "is site for", "isi site me", "isi site mein", "isi site par", "isi site pe", "isi site for", "is tab me", "is tab mein", "is tab par", "is tab pe", "is tab for", "is page me", "is page mein", "is page par", "is page pe", "is page for", "isi tab me", "isi tab mein", "isi tab par", "isi tab pe", "isi tab for", "same tab me", "same tab mein", "same tab for", "this site for", "this website for", "on here for", "here for",
    "yaha se", "yahan se", "yahi se", "yahin se", "yaha par", "yahan par", "yahi par", "yahin par", "yaha pe", "yahan pe", "yahi pe", "yahin pe", "yaha for", "yahan for", "yahi for", "yahin for", "yaha", "yahan", "yahi", "yahin",
    "is me", "is mein", "is pe", "is par", "is for", "isi me", "isi mein", "isi pe", "isi par", "isi for", "isme", "ismein", "ismen", "ispe", "ispar", "idhar"];
pub const HERE_LAST: &[&str] = &["is site me", "is site mein", "is site par", "is site pe", "isi site me", "isi site mein", "isi site par", "isi site pe", "is tab me", "is tab mein", "is tab par", "is tab pe", "is page me", "is page mein", "is page par", "is page pe", "isi tab me", "isi tab mein", "isi tab par", "isi tab pe", "same tab me", "same tab mein", "in the same tab", "in same tab", "in this tab", "on this site", "on this website", "from here", "right here", "over here", "on here", "in here", "here",
    "yaha se", "yahan se", "yahi se", "yahin se", "yaha par", "yahan par", "yahi par", "yahin par", "yaha pe", "yahan pe", "yahi pe", "yahin pe", "yaha", "yahan", "yahi", "yahin", "isme", "ismein", "ispe", "ispar", "idhar"];
pub const NEW_TAB_FIRST: &[&str] = &["ek naye tab me", "ek naye tab mein", "ek naye tab for", "ek new tab me", "ek new tab mein", "ek new tab for", "ne tab me", "ne tab mein", "ne tab for", "nyu tab me", "nyu tab mein", "nyu tab for", "new tab me", "new tab mein", "new tab for", "naye tab me", "naye tab mein", "naye tab for", "nayi tab me", "nayi tab mein", "nayi tab for", "naya tab for"];
pub const NEW_TAB_LAST: &[&str] = &["in a new tab", "in new tab", "on a new tab", "in another tab", "new tab me", "new tab mein", "naye tab me", "naye tab mein", "nayi tab me", "nayi tab mein"];
pub const WEB_SEARCH: &str = "https://www.google.com/search?q=";
/// name|aliases, address, address prefix for a search on that site ("" = none).
/// Where Amazon has a shop of its own, by the country code Windows gives. Elsewhere it is the American one.
pub const AMAZON: &[(&str, &str)] = &[("IN", "in"), ("GB", "co.uk"), ("DE", "de"), ("FR", "fr"), ("IT", "it"), ("ES", "es"), ("NL", "nl"), ("SE", "se"), ("PL", "pl"), ("BE", "com.be"), ("IE", "ie"), ("CA", "ca"), ("MX", "com.mx"),
    ("BR", "com.br"), ("AU", "com.au"), ("JP", "co.jp"), ("SG", "sg"), ("AE", "ae"), ("SA", "sa"), ("EG", "eg"), ("TR", "com.tr"), ("ZA", "co.za")];
pub const SITES: &[(&str, &str, &str)] = &[
    ("Google", "https://www.google.com", WEB_SEARCH),
    ("Gmail|Google mail", "https://mail.google.com", "https://mail.google.com/mail/u/0/#search/"),
    ("YouTube|U Tube|YT", "https://www.youtube.com", "https://www.youtube.com/results?search_query="),
    ("YouTube Music", "https://music.youtube.com", "https://music.youtube.com/search?q="),
    ("YouTube Studio", "https://studio.youtube.com", ""),
    ("Google Docs", "https://docs.google.com", ""),
    ("Google Sheets", "https://sheets.google.com", ""),
    ("Google Slides", "https://slides.google.com", ""),
    ("Google Drive", "https://drive.google.com", "https://drive.google.com/drive/search?q="),
    ("Google Calendar", "https://calendar.google.com", ""),
    ("Google Maps|Maps", "https://maps.google.com", "https://www.google.com/maps/search/?api=1&query="),
    ("Google Meet", "https://meet.google.com", ""),
    ("Google Photos", "https://photos.google.com", ""),
    ("Google Translate", "https://translate.google.com", ""),
    ("Google News", "https://news.google.com", ""),
    ("Google Images", "https://images.google.com", "https://www.google.com/search?tbm=isch&q="),
    ("Google Keep", "https://keep.google.com", ""),
    ("Google Ads", "https://ads.google.com", ""),
    ("Google Analytics", "https://analytics.google.com", ""),
    ("Google Search Console|Search Console", "https://search.google.com/search-console", ""),
    ("Gemini|Google Gemini", "https://gemini.google.com", ""),
    ("ChatGPT|Chat G P T|GPT", "https://chatgpt.com", "https://chatgpt.com/?q="),
    ("Claude|Claude AI", "https://claude.ai", ""),
    ("Perplexity", "https://www.perplexity.ai", "https://www.perplexity.ai/search?q="),
    ("GitHub", "https://github.com", "https://github.com/search?q="),
    ("GitLab", "https://gitlab.com", ""),
    ("Stack Overflow", "https://stackoverflow.com", "https://stackoverflow.com/search?q="),
    ("Hacker News", "https://news.ycombinator.com", "https://hn.algolia.com/?q="),
    ("Reddit", "https://www.reddit.com", "https://www.reddit.com/search/?q="),
    ("Wikipedia", "https://www.wikipedia.org", "https://en.wikipedia.org/w/index.php?search="),
    ("Twitter|X Twitter", "https://x.com", "https://x.com/search?q="),
    ("LinkedIn", "https://www.linkedin.com", "https://www.linkedin.com/search/results/all/?keywords="),
    ("Facebook|FB", "https://www.facebook.com", ""),
    ("Instagram|Insta", "https://www.instagram.com", ""),
    ("Threads", "https://www.threads.net", ""),
    ("TikTok", "https://www.tiktok.com", "https://www.tiktok.com/search?q="),
    ("Pinterest", "https://www.pinterest.com", "https://www.pinterest.com/search/pins/?q="),
    ("Quora", "https://www.quora.com", "https://www.quora.com/search?q="),
    ("Medium", "https://medium.com", "https://medium.com/search?q="),
    ("Substack", "https://substack.com", ""),
    ("WhatsApp|WhatsApp Web", "https://web.whatsapp.com", ""),
    ("Telegram|Telegram Web", "https://web.telegram.org", ""),
    ("Discord", "https://discord.com/app", ""),
    ("Slack", "https://app.slack.com", ""),
    ("Notion", "https://www.notion.so", ""),
    ("Figma", "https://www.figma.com", ""),
    ("Canva", "https://www.canva.com", ""),
    ("Trello", "https://trello.com", ""),
    ("Linear", "https://linear.app", ""),
    ("Jira", "https://www.atlassian.com/software/jira", ""),
    ("Asana", "https://app.asana.com", ""),
    ("Airtable", "https://airtable.com", ""),
    ("Calendly", "https://calendly.com", ""),
    ("Dropbox", "https://www.dropbox.com", ""),
    ("OneDrive", "https://onedrive.live.com", ""),
    ("Outlook", "https://outlook.live.com", ""),
    ("Microsoft Teams|Teams", "https://teams.microsoft.com", ""),
    ("Zoom", "https://zoom.us", ""),
    ("Spotify", "https://open.spotify.com", "https://open.spotify.com/search/"),
    ("SoundCloud", "https://soundcloud.com", "https://soundcloud.com/search?q="),
    ("Netflix", "https://www.netflix.com", "https://www.netflix.com/search?q="),
    ("Prime Video|Amazon Prime", "https://www.primevideo.com", ""),
    ("Hotstar|JioHotstar", "https://www.hotstar.com", ""),
    ("Disney Plus", "https://www.disneyplus.com", ""),
    ("Twitch", "https://www.twitch.tv", "https://www.twitch.tv/search?term="),
    ("IMDb", "https://www.imdb.com", "https://www.imdb.com/find/?q="),
    ("Amazon", "https://www.amazon.com", "https://www.amazon.com/s?k="),
    ("Flipkart", "https://www.flipkart.com", "https://www.flipkart.com/search?q="),
    ("Myntra", "https://www.myntra.com", ""),
    ("eBay", "https://www.ebay.com", "https://www.ebay.com/sch/i.html?_nkw="),
    ("Etsy", "https://www.etsy.com", "https://www.etsy.com/search?q="),
    ("Swiggy", "https://www.swiggy.com", ""),
    ("Zomato", "https://www.zomato.com", ""),
    ("Airbnb", "https://www.airbnb.com", ""),
    ("MakeMyTrip", "https://www.makemytrip.com", ""),
    ("IRCTC", "https://www.irctc.co.in", ""),
    ("Stripe|Stripe Dashboard", "https://dashboard.stripe.com", ""),
    ("PayPal", "https://www.paypal.com", ""),
    ("Shopify", "https://www.shopify.com", ""),
    ("Vercel", "https://vercel.com", ""),
    ("Netlify", "https://www.netlify.com", ""),
    ("Cloudflare", "https://dash.cloudflare.com", ""),
    ("Supabase", "https://supabase.com/dashboard", ""),
    ("Hugging Face", "https://huggingface.co", ""),
    ("LeetCode", "https://leetcode.com", ""),
    ("CodePen", "https://codepen.io", ""),
    ("Replit", "https://replit.com", ""),
    ("NPM", "https://www.npmjs.com", "https://www.npmjs.com/search?q="),
    ("Docs RS", "https://docs.rs", "https://docs.rs/releases/search?query="),
    ("Product Hunt", "https://www.producthunt.com", ""),
    ("Udemy", "https://www.udemy.com", ""),
    ("Coursera", "https://www.coursera.org", ""),
    ("Duolingo", "https://www.duolingo.com", ""),
    ("DuckDuckGo", "https://duckduckgo.com", "https://duckduckgo.com/?q="),
    ("Bing", "https://www.bing.com", "https://www.bing.com/search?q="),
    ("BBC|BBC News", "https://www.bbc.com", ""),
    ("Cricbuzz", "https://www.cricbuzz.com", ""),
    ("Typefully", "https://typefully.com", ""),
    ("Khan Academy", "https://www.khanacademy.org", ""),
    ("ESPNcricinfo|ESPN Cricinfo|Cricinfo", "https://www.espncricinfo.com", ""),
    ("NDTV|N D T V", "https://www.ndtv.com", ""),
    ("W3Schools|W3 Schools|W 3 Schools|W three schools", "https://www.w3schools.com", ""),
    ("GeeksforGeeks", "https://www.geeksforgeeks.org", ""),
    ("Times of India", "https://timesofindia.indiatimes.com", ""),
    ("Hindustan Times", "https://www.hindustantimes.com", ""),
    ("Moneycontrol", "https://www.moneycontrol.com", ""),
    ("BookMyShow", "https://in.bookmyshow.com", ""),
    ("Internet Archive", "https://archive.org", ""),
    ("Goodreads", "https://www.goodreads.com", ""),
    ("Kaggle", "https://www.kaggle.com", ""),
    ("Nykaa", "https://www.nykaa.com", ""),
    ("Meesho", "https://www.meesho.com", ""),
    ("BigBasket", "https://www.bigbasket.com", ""),
    ("JioSaavn", "https://www.jiosaavn.com", ""),
    ("SonyLIV", "https://www.sonyliv.com", ""),
    ("TripAdvisor", "https://www.tripadvisor.com", ""),
];

/// Spoken nickname, full app name.
pub const NICKNAMES: &[(&str, &str)] = &[
    ("vs code", "visual studio code"), ("vscode", "visual studio code"), ("v s code", "visual studio code"), ("code", "visual studio code"), ("code editor", "visual studio code"),
    ("calc", "calculator"), ("file manager", "file explorer"), ("explorer", "file explorer"), ("files", "file explorer"), ("my computer", "file explorer"),
    ("browser", "google chrome"), ("vlc", "vlc media player"), ("obs", "obs studio"), ("windows settings", "settings"), ("system settings", "settings"),
    ("paint", "paint"), ("terminal", "windows terminal"), ("snip tool", "snipping tool"), ("power point", "microsoft powerpoint"), ("ppt", "microsoft powerpoint"),
];

/// Executable name, what people call it.
pub const EXES: &[(&str, &str)] = &[
    ("chrome", "google chrome|browser"), ("msedge", "microsoft edge|edge|browser"), ("firefox", "mozilla firefox|browser"), ("brave", "brave browser|browser"),
    ("code", "visual studio code|vs code|v s code|code editor"), ("winword", "microsoft word|word"), ("excel", "microsoft excel"), ("powerpnt", "microsoft powerpoint|powerpoint"),
    ("explorer", "file explorer|files"), ("windowsterminal", "windows terminal|terminal"), ("ms-teams", "microsoft teams|teams"), ("olk", "outlook"),
    ("photoshop", "adobe photoshop"), ("adobe premiere pro", "premiere pro"), ("obs64", "obs studio|obs"), ("vlc", "vlc media player"), ("systemsettings", "settings"),
    ("calculatorapp", "calculator|calc"), ("mspaint", "paint"),
];
pub const VENDORS: &[&str] = &["microsoft", "google", "adobe", "mozilla"];

/// Misheard or variant spellings, applied to whole words. Longer phrases first within a group.
pub const REWRITES: &[(&str, &str)] = &[
    ("oh pen", "open"), ("o pen", "open"), ("opun", "open"), ("opne", "open"), ("opened up", "open"), ("open up", "open"), ("vol", "volume"), ("volumes", "volume"),
    ("minimise", "minimize"), ("minimised", "minimize"), ("maximise", "maximize"), ("scroll it", "scroll"), ("un mute", "unmute"), ("screen shot", "screenshot"),
    ("dot calm", "dot com"), ("dot come", "dot com"), ("w w w dot", ""), ("triple w dot", ""), ("www dot", ""),
    ("hope in", "open"), ("new tap", "new tab"), ("next tap", "next tab"), ("previous tap", "previous tab"),
    ("i feel like opening", "open"),
    ("krdo", "karo"), ("kijiye", "karo"), ("khol", "kholo"), ("yah", "yeh"), ("kholo hai", "kholo"), ("karo hai", "karo"), ("kare hai", "karo"), ("gaane ki awaaz", "awaaz"), ("thodi si", "thodi"), ("bandh", "band"), ("bund karo", "band karo"), ("close karo", "band karo"),
    ("open karo", "kholo"), ("chalu karo", "kholo"), ("start karo", "kholo"), ("on karo", "kholo"),
    ("play karo", "chalao"), ("barhao", "badhao"), ("badha", "badhao"), ("aur badhao", "badhao"), ("aur kam", "kam"), ("aur zyada", "zyada"), ("thora", "thoda"), ("thori", "thodi"), ("search karo", "dhoondo"),
];

/// Romanised Hindi has no fixed spelling. Any spelling that folds to the same letters (see `text::fold`) becomes this one.
pub const SPELLINGS: &[&str] = &["awaaz", "thoda", "thodi", "badhao", "neeche", "peeche", "pichla", "pichli", "pichle", "agla", "agli", "agle", "gaana", "gaane", "zyada", "dhire", "upar", "wapas",
    "kholo", "chalao", "karo", "roko", "ruko", "dhoondo", "dijiye", "lijiye", "jaiye", "tez", "dikhao", "chahiye"];
/// Loanwords as Devanagari spells them, where the consonants alone do not find the English word.
pub const LOANS: &[(&str, &str)] = &[("fir", "phir"), ("yutyub", "youtube"), ("jimel", "gmail"), ("jimeil", "gmail"), ("yu tyub", "youtube"), ("vard", "word"), ("ej", "edge"), ("zum", "zoom"), ("jum", "zoom"), ("yah", "yeh"), ("kantrol", "control"), ("baind", "band"), ("bend", "band"), ("men", "mein"), ("fail", "file"),
    ("sang", "song"), ("saung", "song"), ("myujik", "music"), ("minimaij", "minimize"), ("maiksimaij", "maximize"), ("kloz", "close"), ("kloj", "close"), ("taib", "tab"), ("teb", "tab"), ("tab", "tab"), ("bek", "back"), ("baik", "back"),
    ("send", "send"), ("dilit", "delete"), ("pej", "page"), ("pose", "pause"), ("paz", "pause"), ("plaja", "play"), ("ap", "app"), ("aip", "app"), ("ai", "ai")];
/// English command words that turn up inside Devanagari, matched by sound. The risky ones are here so that they are recognised and refused.
pub const SPOKEN_ENGLISH: &[&str] = &["open", "close", "start", "stop", "play", "pause", "next", "previous", "volume", "sound", "mute", "unmute", "music", "song", "video", "tab", "window", "page", "scroll", "refresh",
    "reload", "copy", "paste", "undo", "save", "file", "folder", "screenshot", "desktop", "minimize", "maximize", "search", "switch", "zoom", "percent", "full", "delete", "remove", "message", "email", "order", "restart",
    "shutdown", "install", "uninstall", "format", "password", "payment", "submit", "download", "computer", "laptop", "phone"];

/// English-looking spellings of Hindi command words, as an English-only recogniser writes them. Tried only when nothing else fits.
pub const GARBLED: &[(&str, &str)] = &[("a was", "awaaz"), ("caro", "karo"), ("carlo", "karo"), ("carol", "karo"), ("cholo", "kholo"), ("come karo", "kam karo"), ("calm karo", "kam karo"), ("com karo", "kam karo"), ("cum karo", "kam karo"), ("bun karo", "band karo"),
    ("ban karo", "band karo"), ("burn karo", "band karo"), ("bond karo", "band karo"), ("our was", "awaaz"), ("our vase", "awaaz"), ("are was", "awaaz"), ("volume but how", "volume badhao"), ("awaaz but how", "awaaz badhao"), ("volume bad how", "volume badhao"), ("awaaz bad how", "awaaz badhao"), ("gonna", "gaana"),
    ("ghana", "gaana"), ("ugly", "agla"), ("a glass", "agla"), ("agla tap", "agla tab"), ("this tap", "this tab"), ("lelow", "lo"), ("chalow", "chalao")];
/// Hindi command words an unknown last word may stand for.
pub const HINDI_SOUNDS: &[&str] = &["kholo", "karo", "chalao", "roko", "badhao"];

/// Verb stem, request form. "khol do", "kholdo", "kholna" and "kholiye" are all "kholo".
pub const STEMS: &[(&str, &str)] = &[("khol", "kholo"), ("kar", "karo"), ("chala", "chalao"), ("laga", "chalao"), ("baja", "chalao"), ("badha", "badhao"), ("rok", "roko"), ("ruk", "ruko"), ("badal", "badlo"), ("dikha", "dikhao"),
    ("dhoond", "dhoondo"), ("le", "lo"), ("kheech", "lo")];
/// What may follow a stem as its own word. Past forms ("diya", "liya") are not requests.
pub const REQUEST: &[&str] = &["do", "de", "dena", "dijiye", "dijiyega", "lo", "lena", "lijiye", "jao", "ja", "jaiye"];
/// What may follow a stem in the same word, besides `REQUEST`.
pub const ENDINGS: &[&str] = &["o", "na", "iye", "iyega"];

/// Words a mishearing may be turned into. Nothing here can close, delete, send or spend.
pub const SOUNDS: &[&str] = &["open", "launch", "switch", "minimize", "maximize", "scroll", "pause", "play", "music", "song", "track", "video", "next", "previous", "skip", "volume", "mute", "unmute",
    "increase", "decrease", "down", "bottom", "window", "page", "screen", "screenshot", "desktop", "folder", "refresh", "reload", "copy", "paste", "undo", "percent",
    "fifteen", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety", "hundred"];

/// Hinglish words with one safe English meaning in a command.
pub const HINDI: &[(&str, &str)] = &[
    ("awaaz", "volume"), ("gaana", "song"), ("gaane", "song"), ("agla", "next"), ("agli", "next"), ("pichla", "previous"), ("pichli", "previous"),
    ("agle", "next"), ("pichle", "previous"), ("neeche", "down"), ("upar", "up"), ("thoda", "little"), ("thodi", "little"), ("badhao", "louder"), ("zyada", "louder"), ("tez", "louder"), ("kam", "quieter"),
    ("dhire", "quieter"), ("ko", ""), ("mera", ""), ("meri", ""), ("mere", ""), ("wala", ""), ("wali", ""), ("yaar", ""), ("bhai", ""), ("zara", ""), ("jara", ""), ("ek", ""),
];

pub const FILLERS: &[&str] = &["um", "umm", "uh", "uhh", "uhm", "er", "erm", "hm", "hmm", "mm", "mmm", "ah", "eh"];

/// Removed from the front, repeatedly.
pub const LEAD: &[&str] = &["hey skyjet", "ok skyjet", "okay skyjet", "skyjet", "hey sky jet", "ok sky jet", "okay sky jet", "sky jet", "hey skyfall", "ok skyfall", "okay skyfall", "skyfall", "can you maybe", "could you maybe", "would you mind", "do you mind", "can you", "can we", "could you", "could we", "would you", "will you", "i want you to", "i would like you to",
    "i want to", "i wanna", "i need you to", "i need to", "id like to", "id like you to", "go ahead and", "lets", "let us", "please", "kindly", "just", "now", "ok", "okay", "hey", "so",
    "well", "alright", "right", "and", "then", "also", "quickly", "actually", "yes", "yeah", "zara", "bhai", "yaar", "arre", "accha", "mujhe", "ek baar", "ek bar", "i was wondering if you could", "help me", "you know what", "i think", "i guess", "you know", "basically"];
pub const TAIL: &[&str] = &["for me", "jaldi", "jaldi se", "please", "right now", "now", "thanks", "thank you", "yaar", "bhai", "na", "plz", "quickly", "will you", "would you", "if you can", "ji", "real quick", "quick", "once", "instead", "for a second", "for a sec", "for a minute", "for a moment", "for a bit"];

/// "X <marker> Y" means Y. The last one wins.
pub const CORRECTIONS: &[&str] = &["no wait", "wait no", "no sorry", "sorry no", "no i mean", "no i meant", "i mean", "i meant", "actually no", "no actually", "scratch that", "make that",
    "or rather", "sorry", "actually", "wait", "no", "nahi nahi", "nahi", "arre nahi", "no no", "or no", "oops"];

/// Never handled locally, wherever the word appears outside a search or dictation.
pub const DANGER: &[&str] = &["send", "buy", "pay", "purchase", "delete", "remove", "erase", "transfer", "uninstall", "install", "shutdown", "restart", "reboot", "checkout", "submit", "publish",
    "subscribe", "unsubscribe", "donate", "withdraw", "execute", "wipe", "destroy", "deploy", "password", "bhejo", "bhej", "mitao", "hatao", "kharido", "paise"];
/// Never handled locally when a clause starts with it.
pub const DANGER_VERBS: &[&str] = &["email", "mail", "message", "text", "call", "order", "book", "post", "tweet", "share", "reply", "format", "kill", "shut", "empty", "download", "upload",
    "forward", "log", "sign", "accept", "lock", "write", "draft", "click", "tap", "tell", "rename", "move", "create", "add", "like", "fill", "press"];
pub const QUESTION: &[&str] = &["what", "whats", "why", "how", "hows", "who", "whos", "whose", "when", "whens", "where", "wheres", "which", "is", "are", "am", "was", "were", "does", "do", "did",
    "should", "can", "could", "would", "will", "has", "have", "kya", "kyun", "kyu", "kaise", "kab", "kahan", "kaun", "kitna", "kitne", "kitni"];
/// These decide the meaning even in the middle of a sentence.
pub const ANYWHERE_QUESTION: &[&str] = &["kya", "kyun", "kyu", "kaise", "kab", "kahan", "kaun", "kitna", "kitne", "kitni"];
pub const NEGATION: &[&str] = &["dont", "not", "never", "mat", "nahi", "nahin", "without", "unless", "if", "until"];

/// Verbs that can start a local command. Used to spot where one clause ends and the next begins.
pub const VERBS: &[&str] = &["open", "launch", "start", "run", "close", "quit", "exit", "minimize", "maximize", "hide", "restore", "switch", "focus", "go", "snap", "put", "bring", "pull", "fire",
    "mute", "unmute", "volume", "turn", "set", "make", "increase", "decrease", "raise", "lower", "play", "pause", "resume", "skip", "stop", "scroll", "type", "dictate", "search", "google", "look",
    "find", "convert", "copy", "paste", "undo", "redo", "save", "refresh", "reload", "take", "show", "press", "reopen", "zoom", "select", "do", "check", "browse", "kholo", "chalao"];

/// Verbs that carry over to the next name: "open chrome and notepad".
pub const SLOTS: &[&str] = &["open", "launch", "start", "close", "minimize", "maximize", "snap", "put", "dock"];
/// Between two commands. Longer phrases first.
pub const JOINS: &[&str] = &["and after that", "after that", "and also", "uske baad", "usake baad", "iske baad", "isake baad", "and", "then", "aur", "phir"];
/// After "then", these start a new command even if a search text came before.
pub const NEW_CLAUSE: &[&str] = &["open", "launch", "close", "minimize", "maximize", "switch", "mute", "unmute", "scroll", "search", "google", "snap"];
/// "play the first video" points at something on the page; it is not a search text.
pub const POINTING: &[&str] = &["first", "second", "third", "last", "latest", "newest", "best", "cheapest", "something", "anything", "this", "that", "it", "my", "some", "random", "playlist", "one", "next", "previous", "top", "any"];
/// In a clause of its own these govern the whole sentence.
pub const CONDITION: &[&str] = &["if", "unless", "when", "whenever", "until", "agar", "jab", "tomorrow", "tonight", "later"];

/// App and site names that are also everyday words.
pub const ORDINARY: &[&str] = &["word", "paint", "photos", "camera", "steam", "code", "files", "teams", "slack", "zoom", "notion", "medium", "threads", "outlook", "settings", "discord", "linear",
    "edge", "excel", "terminal", "explorer", "desktop", "pictures", "videos", "documents", "downloads", "music", "home", "amazon", "claude"];

pub const FOLDERS: &[&str] = &["downloads", "documents", "desktop", "pictures", "videos", "music", "home"];
pub const TLDS: &[&str] = &["com", "org", "net", "io", "in", "ai", "dev", "app", "co", "uk", "us", "edu", "gov", "me", "tv", "info", "xyz", "so", "to", "ly", "gg", "fm", "tech", "store", "online",
    "site", "cloud", "design", "news", "live", "blog", "page", "link", "ca", "au", "de", "fr", "jp", "eu", "nl", "br", "la", "cc", "biz", "pro", "club", "shop", "space", "world"];

pub const VOL_NOUN: &[&str] = &["volume", "sound", "audio"];
pub const VOL_UP: &[&str] = &["up", "pump", "increase", "raise", "louder", "higher", "crank", "boost", "bump", "more"];
pub const VOL_DOWN: &[&str] = &["down", "decrease", "reduce", "lower", "quieter", "softer", "less", "drop"];
pub const SMALL: &[&str] = &["little", "bit", "slightly", "tad", "touch", "notch"];
pub const BIG: &[&str] = &["lot", "much", "way"];
pub const GLUE: &[&str] = &["turn", "set", "make", "put", "the", "to", "at", "by", "it", "a", "of", "karo", "level", "percent", "system", "my", "change", "keep", "pe", "par", "please", "some", "just", "bring", "and", "too", "is", "on", "give", "me", "around", "about", "like"];
