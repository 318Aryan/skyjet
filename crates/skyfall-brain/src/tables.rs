//! Everything the resolver knows by heart. Adding a phrase or a site here needs no code.
use skyfall_core::{Control, MediaOp, Mode, VolumeOp, WindowOp};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Key(&'static str), Media(MediaOp), Vol(VolumeOp), Win(WindowOp), Ctl(Control), Previous,
    /// Wheel notches, down is positive.
    Scroll(i32),
    Again, More, Less, Other, UndoVolume, Undo, Noise,
    /// Looks like a local command but is not one. Keeps the classifier from guessing.
    Claude,
}
use Do::*;

/// Exact phrases, and the examples the Tier 2 classifier generalises from. `|` separates phrasings.
/// "the", "a", "an", "my" and "please" are ignored on both sides.
pub const PHRASES: &[(&str, Do)] = &[
    ("stop|stop it|stop that|stop now|stop everything|cancel|cancel that|cancel it|cancel this|abort|halt|never mind|nevermind|forget it|leave it|enough|no stop|wait stop|band karo|bas|bas karo|ruko|rehne do|chhodo|chodo", Ctl(Control::Stop)),
    ("pause|wait|hold on|hang on|wait a second|wait a minute|wait a moment|one second|one moment|just a second|ek minute|ek second", Ctl(Control::Pause)),
    ("continue|resume|keep going|carry on|go on|proceed|jaari rakho|chalu rakho|aage badho", Ctl(Control::Resume)),
    ("yes|yeah|yep|yup|yes please|yes do it|do it|go ahead|yes go ahead|yeah go ahead|sure|sure go ahead|confirm|approve|approved|allow it|haan|han|haan karo|haan kar do|theek hai karo", Ctl(Control::Approve)),
    ("no|nope|nah|no thanks|no thank you|deny|reject|dont|dont do it|dont do that|do not do that|do not do it|no dont|nahi|nahin|mat karo|nahi mat karo", Ctl(Control::Deny)),
    ("stop listening|stop hearing me|mic off|turn off microphone|turn microphone off|sunna band karo", Ctl(Control::StopListening)),
    ("ask mode|switch to ask mode|go to ask mode|go into ask mode|enter ask mode", Ctl(Control::Mode(Mode::Ask))),
    ("guide mode|switch to guide mode|go to guide mode|go into guide mode|enter guide mode", Ctl(Control::Mode(Mode::Guide))),
    ("execute mode|switch to execute mode|go to execute mode|go into execute mode|enter execute mode", Ctl(Control::Mode(Mode::Execute))),
    ("workflow mode|switch to workflow mode|go to workflow mode|go into workflow mode|enter workflow mode", Ctl(Control::Mode(Mode::Workflow))),
    ("thanks|thank you|thank you so much|thanks lot|bye|ok|okay|hello|hi|hey|you|so|and|theek hai|accha|shukriya|hey skyfall|skyfall", Noise),

    ("again|do that again|do it again|repeat|repeat that|once more|one more time|same again|phir se|phir se karo", Again),
    ("little more|bit more|more|some more|even more|aur|aur thoda|thoda aur|aur karo", More),
    ("little less|bit less|less|not so much|too much", Less),
    ("other one|no other one|other window|not that one other one|dusra wala", Other),
    ("undo volume change|undo that volume change|undo volume|put volume back|restore volume|change volume back", UndoVolume),
    ("undo|undo that|undo it|undo this|undo last change|take that back", Undo),

    ("turn it up|louder|make it louder|sound louder|speak up|i cant hear anything|i cant hear it|i can barely hear it|i can barely hear this|its too quiet|this is too quiet|its too low|its so quiet|bump it up|sunai nahi de raha", Vol(VolumeOp::Up(10))),
    ("turn it down|turn that down|quieter|softer|make it quieter|make it softer|its too loud|this is too loud|this is way too loud|its way too loud|thats too loud|its so loud|too loud|too noisy|its hurting my ears|bahut tez hai", Vol(VolumeOp::Down(10))),
    ("mute|mute it|mute this|mute that|mute sound|mute audio|mute volume|mute everything|mute computer|silence|shut sound off|kill sound|turn off sound|turn sound off|turn off audio|cut sound|mute karo", Vol(VolumeOp::Mute)),
    ("unmute|unmute it|unmute sound|unmute audio|turn sound back on|turn sound on|turn on sound|turn audio back on|sound on|bring sound back|unmute karo", Vol(VolumeOp::Unmute)),

    ("next song|next track|play next song|play next track|next video|play next video|skip|skip this|skip song|skip this song|skip track|skip this track|skip to next song|i dont like this song|change song|agla song|song badlo", Media(MediaOp::Next)),
    ("previous song|previous track|last song|play previous song|play previous track|go back to previous song|go back song|play last song|previous video", Media(MediaOp::Previous)),
    ("pause music|pause song|pause video|pause this song|pause this video|pause playback|pause audio|pause media|hold music|pause movie", Media(MediaOp::Pause)),
    ("play|play music|play song|play video|resume music|resume song|resume video|resume playback|unpause|unpause music|unpause video|continue music|continue video|continue playing|start music|song chalao", Media(MediaOp::Play)),
    ("play pause|toggle playback", Media(MediaOp::PlayPause)),
    ("stop music|stop song|stop video|stop playback|stop playing|stop playing music|turn off music|turn music off", Media(MediaOp::Stop)),

    ("copy|copy that|copy this|copy it|copy selection|copy selected text|copy text|copy karo", Key("ctrl+c")),
    ("paste|paste it|paste that|paste this|paste here|paste it here|paste karo", Key("ctrl+v")),
    ("cut|cut this|cut that|cut it|cut selection|cut selected text", Key("ctrl+x")),
    ("redo|redo that|redo it", Key("ctrl+y")),
    ("save|save this|save it|save that|save file|save this file|save document|save this document|save my work|save karo", Key("ctrl+s")),
    ("select all|select everything|select all text|highlight everything", Key("ctrl+a")),
    ("find on page|find in page|find on this page|search this page|open find bar", Key("ctrl+f")),
    ("take screenshot|screenshot|capture screenshot|capture screen|take screen shot|take picture of screen|screenshot lo|grab screenshot|take screenshot of screen", Key("win+printscreen")),
    ("show desktop|show me desktop|go to desktop|minimize everything|minimize all windows|minimize all|hide all windows|hide everything|clear screen|get everything out of way", Key("win+d")),
    ("open task manager|show task manager", Key("ctrl+shift+escape")),
    ("task view|show all windows|show all my windows|show open windows", Key("win+tab")),
    ("new tab|open new tab|open tab|open another tab|open up new tab|naya tab kholo|ek naya tab kholo|naya tab", Key("ctrl+t")),
    ("new window|open new window|open another window", Key("ctrl+n")),
    ("close tab|close this tab|close current tab|shut this tab|close that tab|get rid of this tab|tab band karo|close tab karo", Key("ctrl+w")),
    ("next tab|go to next tab|switch to next tab|move to next tab|one tab over|next tab karo", Key("ctrl+tab")),
    ("previous tab|go to previous tab|switch to previous tab|last tab|go back tab|move to previous tab", Key("ctrl+shift+tab")),
    ("reopen tab|reopen closed tab|reopen last tab|reopen last closed tab|restore tab|restore closed tab|bring back tab|bring back that tab|bring back closed tab|bring back tab i closed|bring back last tab|undo close tab|open closed tab again|i closed that tab by mistake", Key("ctrl+shift+t")),
    ("go back|back|go back page|go back one page|previous page|page back|back page|take me back|piche jao|peeche jao", Key("alt+left")),
    ("go forward|forward|go forward page|forward page|go forward one page", Key("alt+right")),
    ("refresh|refresh page|refresh this page|refresh this|refresh it|reload|reload page|reload this page|refresh karo", Key("f5")),
    ("zoom in|make text bigger|make everything bigger|zoom in bit", Key("ctrl+plus")),
    ("zoom out|make text smaller|make everything smaller|zoom out bit", Key("ctrl+minus")),
    ("reset zoom|normal zoom|zoom back to normal", Key("ctrl+0")),
    ("full screen|go full screen|fullscreen|enter full screen|exit full screen|leave full screen", Key("f11")),
    ("scroll to top|scroll to very top|go to top|go to top of page|scroll all way up|top of page|back to top", Key("ctrl+home")),
    ("scroll to bottom|scroll to very bottom|go to bottom|go to bottom of page|scroll all way down|bottom of page|scroll to end", Key("ctrl+end")),

    ("go down|go down little|move down|down karo|show me more of page|see whats below", Scroll(5)),
    ("go up|go up little|move up page|up karo|see whats above", Scroll(-5)),

    ("previous window|switch to previous window|go back to previous window|go back to last window|last window|switch back|switch windows|switch window|alt tab|go to previous window|go back to previous thing|go back to last thing|go back to what i was doing|take me back to what i was doing|back to where i was|back to previous app|switch to last app", Previous),
    ("minimize|minimize it|minimize this|minimize that|minimize window|minimize this window|minimize current window|hide this|hide this window|hide window|hide it|get this out of way|get this out of my way|get this window out of way|move this out of way|put this away|chhota karo", Win(WindowOp::Minimize)),
    ("maximize|maximize it|maximize this|maximize window|maximize this window|make this full size|make this bigger|make window bigger|make it full size|make this window full size|fill screen with this|bada karo", Win(WindowOp::Maximize)),
    ("restore window|restore this window|unmaximize|unmaximize this|make window normal size", Win(WindowOp::Restore)),
    ("close window|close this|close this window|close it|close that|close current window|close this app|close this program|close app|quit this app|exit this app|im done with this window|isko band karo|ise band karo|yeh band karo|ye window band karo|window band karo", Win(WindowOp::Close)),

    ("mute tab|mute this tab|unmute tab|unmute this tab|mute microphone|mute mic|close all tabs|close other tabs|close all windows|close everything|turn it off|turn it on|turn this off|save as|save all|save this as|\
      copy everything on page|play something|play something else|move this|open this|open it|open that|show me|go home|make it work|undo everything|take me home|select this|cut video|pause download", Claude),
];

/// name|aliases, address, address prefix for a search on that site ("" = none).
pub const SITES: &[(&str, &str, &str)] = &[
    ("Google", "https://www.google.com", "https://www.google.com/search?q="),
    ("Gmail|Google mail", "https://mail.google.com", "https://mail.google.com/mail/u/0/#search/"),
    ("YouTube", "https://www.youtube.com", "https://www.youtube.com/results?search_query="),
    ("YouTube Music", "https://music.youtube.com", "https://music.youtube.com/search?q="),
    ("YouTube Studio", "https://studio.youtube.com", ""),
    ("Google Docs", "https://docs.google.com", ""),
    ("Google Sheets", "https://sheets.google.com", ""),
    ("Google Slides", "https://slides.google.com", ""),
    ("Google Drive", "https://drive.google.com", "https://drive.google.com/drive/search?q="),
    ("Google Calendar", "https://calendar.google.com", ""),
    ("Google Maps", "https://maps.google.com", "https://www.google.com/maps/search/?api=1&query="),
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
    ("ChatGPT|Chat G P T", "https://chatgpt.com", ""),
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
    ("Facebook", "https://www.facebook.com", ""),
    ("Instagram", "https://www.instagram.com", ""),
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
    ("calculatorapp", "calculator|calc"),
];
pub const VENDORS: &[&str] = &["microsoft", "google", "adobe", "mozilla"];

/// Misheard or variant spellings, applied to whole words. Longer phrases first within a group.
pub const REWRITES: &[(&str, &str)] = &[
    ("oh pen", "open"), ("o pen", "open"), ("opun", "open"), ("opne", "open"), ("opened up", "open"), ("open up", "open"), ("vol", "volume"), ("volumes", "volume"),
    ("minimise", "minimize"), ("minimised", "minimize"), ("maximise", "maximize"), ("scrol", "scroll"), ("scroll it", "scroll"), ("un mute", "unmute"), ("screen shot", "screenshot"),
    ("dot calm", "dot com"), ("dot come", "dot com"), ("w w w dot", ""), ("triple w dot", ""), ("www dot", ""),
    ("kar do", "karo"), ("kar de", "karo"), ("kar dena", "karo"), ("kar dijiye", "karo"), ("kardo", "karo"), ("karde", "karo"), ("kardena", "karo"), ("krdo", "karo"), ("karna", "karo"), ("kijiye", "karo"),
    ("khol do", "kholo"), ("khol de", "kholo"), ("khol dena", "kholo"), ("kholdo", "kholo"), ("khol", "kholo"), ("kholna", "kholo"), ("kholiye", "kholo"),
    ("open karo", "kholo"), ("chalu karo", "kholo"), ("start karo", "kholo"), ("on karo", "kholo"),
    ("chala do", "chalao"), ("chala de", "chalao"), ("chalado", "chalao"), ("bajao", "chalao"), ("baja do", "chalao"), ("laga do", "chalao"), ("lagao", "chalao"), ("play karo", "chalao"),
    ("badha do", "badhao"), ("badha de", "badhao"), ("badhado", "badhao"), ("badao", "badhao"), ("barhao", "badhao"), ("badha", "badhao"),
    ("ruk jao", "ruko"), ("ruk ja", "ruko"), ("rukja", "ruko"), ("dhundo", "dhoondo"), ("dhundho", "dhoondo"), ("search karo", "dhoondo"), ("google karo", "dhoondo"),
    ("awaz", "awaaz"), ("aawaz", "awaaz"), ("awaaj", "awaaz"), ("avaaz", "awaaz"), ("avaz", "awaaz"), ("close karo", "band karo"), ("bandh karo", "band karo"), ("bund karo", "band karo"),
];

/// Hinglish words with one safe English meaning in a command.
pub const HINDI: &[(&str, &str)] = &[
    ("awaaz", "volume"), ("gaana", "song"), ("gana", "song"), ("gaane", "song"), ("agla", "next"), ("agli", "next"), ("pichla", "previous"), ("pichli", "previous"),
    ("neeche", "down"), ("niche", "down"), ("upar", "up"), ("oopar", "up"), ("thoda", "little"), ("thodi", "little"), ("badhao", "up"), ("zyada", "up"), ("tez", "up"), ("kam", "down"),
    ("dhire", "down"), ("ko", ""), ("mera", ""), ("meri", ""), ("mere", ""), ("wala", ""), ("wali", ""), ("yaar", ""), ("bhai", ""), ("zara", ""), ("jara", ""),
];

pub const FILLERS: &[&str] = &["um", "umm", "uh", "uhh", "uhm", "er", "erm", "hm", "hmm", "mm", "mmm", "ah", "eh"];

/// Removed from the front, repeatedly.
pub const LEAD: &[&str] = &["hey skyfall", "ok skyfall", "okay skyfall", "skyfall", "can you", "could you", "would you", "will you", "i want you to", "i would like you to",
    "i want to", "i wanna", "i need you to", "i need to", "id like to", "id like you to", "go ahead and", "lets", "let us", "please", "kindly", "just", "now", "ok", "okay", "hey", "so",
    "well", "alright", "right", "and", "then", "also", "quickly", "actually", "yes", "yeah", "zara", "bhai", "yaar", "arre", "accha"];
pub const TAIL: &[&str] = &["for me", "please", "right now", "now", "thanks", "thank you", "yaar", "bhai", "na", "plz", "quickly", "will you", "would you", "if you can"];

/// "X <marker> Y" means Y. The last one wins.
pub const CORRECTIONS: &[&str] = &["no wait", "wait no", "no sorry", "sorry no", "no i mean", "no i meant", "i mean", "i meant", "actually no", "no actually", "scratch that", "make that",
    "or rather", "sorry", "actually", "wait", "no", "nahi nahi", "nahi", "arre nahi"];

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
    "find", "copy", "paste", "undo", "redo", "save", "refresh", "reload", "take", "show", "press", "reopen", "zoom", "select", "do", "kholo", "chalao"];

pub const FOLDERS: &[&str] = &["downloads", "documents", "desktop", "pictures", "videos", "music", "home"];
pub const TLDS: &[&str] = &["com", "org", "net", "io", "in", "ai", "dev", "app", "co", "uk", "us", "edu", "gov", "me", "tv", "info", "xyz", "so", "to", "ly", "gg", "fm", "tech", "store", "online",
    "site", "cloud", "design", "news", "live", "blog", "page", "link", "ca", "au", "de", "fr", "jp", "eu", "nl", "br", "sh", "rs", "la", "cc", "biz", "pro", "club", "shop", "space", "world"];

pub const VOL_NOUN: &[&str] = &["volume", "sound", "audio"];
pub const VOL_UP: &[&str] = &["up", "increase", "raise", "louder", "higher", "crank", "boost", "bump", "more"];
pub const VOL_DOWN: &[&str] = &["down", "decrease", "reduce", "lower", "quieter", "softer", "less", "drop"];
pub const SMALL: &[&str] = &["little", "bit", "slightly", "tad", "touch", "notch"];
pub const BIG: &[&str] = &["lot", "much", "way"];
pub const GLUE: &[&str] = &["turn", "set", "make", "put", "the", "to", "at", "by", "it", "a", "of", "karo", "level", "percent", "system", "my", "change", "keep", "pe", "par", "please", "some", "just", "bring", "and", "too", "is", "on", "give", "me"];
