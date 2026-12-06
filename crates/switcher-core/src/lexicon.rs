//! Встроенные словари (служебные слова EN, IT/игровые термины, частотные русские слова)
//! и быстрые фонотактические проверки раскладки без использования нейросетей.

use crate::keymap::is_russian_letter;
use std::collections::HashSet;
use std::sync::OnceLock;

const ENGLISH_CORE: &[&str] = &[
    // Местоимения, предлоги, союзы, вспомогательные слова, частые 2-5 букв и CLI/IT-аббревиатуры
    "a", "ai", "am", "an", "as", "at", "be", "bun", "by", "cd", "ci", "cp", "cs", "db", "do",
    "fd", "gh", "go", "he", "hi", "hr", "id", "if", "in", "io", "is", "it", "jq", "js", "ls",
    "me", "ml", "mv", "my", "no", "npm", "npx", "of", "ok", "on", "or", "os", "ox", "pip", "pnpm",
    "pr", "ps", "py", "rg", "rm", "rs", "sh", "so", "to", "ts", "up", "us", "uv", "vs", "we",
    "yarn", "yo",
    "act", "add", "age", "ago", "aid", "aim", "air", "all", "and", "any", "app", "arc", "are",
    "arm", "art", "ask", "bad", "bag", "ban", "bar", "bat", "bay", "bed", "bet", "bid", "big",
    "bin", "bit", "bot", "box", "boy", "bro", "bug", "bus", "but", "buy", "bye", "can", "cap",
    "car", "cat", "cfg", "cli", "cmd", "cpu", "cry", "cup", "cut", "day", "dev", "did", "die",
    "dig", "dim", "dip", "dir", "dna", "dns", "doc", "dog", "dot", "dpi", "dry", "due", "duo",
    "ear", "eat", "eco", "egg", "elo", "end", "env", "era", "err", "eve", "exe", "eye", "faq",
    "far", "fat", "fax", "fee", "few", "fit", "fix", "fly", "fmt", "for", "fps", "fun", "gap",
    "gas", "gay", "get", "gg", "gig", "git", "gl", "god", "got", "gpu", "gui", "gun", "gut",
    "guy", "gym", "had", "has", "hat", "her", "hex", "hey", "hid", "him", "his", "hit", "hot",
    "how", "hub", "hud", "hug", "ice", "ide", "idk", "ill", "imo", "imp", "ink", "int", "ios",
    "ip", "its", "jam", "jar", "jaw", "jet", "job", "joy", "key", "kid", "kin", "kit", "lab",
    "lag", "lan", "lap", "law", "lay", "led", "leg", "let", "lib", "lid", "lie", "lip", "lit",
    "log", "lol", "lot", "low", "ltd", "mac", "mad", "man", "map", "max", "may", "men", "met",
    "mic", "mid", "min", "mix", "mmr", "mob", "mod", "mom", "mvp", "nap", "nav", "net", "new",
    "nil", "nod", "nor", "not", "now", "npc", "nut", "odd", "off", "oil", "old", "omg", "one",
    "ops", "opt", "orb", "ore", "org", "our", "out", "owe", "own", "pad", "pal", "pan", "par",
    "pat", "pay", "pc", "pdf", "pen", "per", "pet", "php", "pic", "pie", "pin", "pit", "pkg",
    "pls", "plz", "pod", "pop", "pot", "pow", "pro", "ptr", "pub", "put", "pvp", "pve", "qa",
    "qty", "ram", "ran", "rap", "rat", "raw", "ray", "red", "ref", "rep", "req", "res", "rgb",
    "rid", "rig", "rim", "rip", "rob", "rod", "row", "rpg", "rpm", "rts", "rub", "rug", "run",
    "sad", "sap", "sat", "saw", "say", "sdk", "sea", "sec", "see", "set", "sfx", "she", "shy",
    "sim", "sin", "sip", "sir", "sit", "six", "ski", "sky", "sly", "sob", "sod", "son", "spa",
    "spy", "sql", "src", "ssd", "ssh", "std", "sub", "sum", "sun", "sup", "sys", "tab", "tag",
    "tan", "tap", "tar", "tax", "tcp", "tea", "ten", "the", "thx", "tie", "tin", "tip", "toe",
    "ton", "too", "top", "tot", "toy", "try", "tux", "two", "udp", "ui", "url", "usb", "use",
    "ux", "van", "var", "vet", "vfx", "via", "vid", "vim", "vip", "vm", "vpn", "vrm", "war",
    "was", "way", "web", "wet", "who", "why", "win", "wit", "won", "wow", "wp", "wtf", "www",
    "xml", "yes", "yet", "you", "zen", "zip", "zoo",
    // Более длинные частые слова, IT, игры, сленг, имена проектов и инструментов
    "able", "about", "above", "access", "account", "action", "active", "actual", "adapter",
    "admin", "after", "again", "agent", "agree", "ahead", "airpods", "alert", "alias", "align",
    "alive", "allow", "almost", "alone", "along", "alpha", "already", "also", "always", "amd",
    "among", "amount", "android", "angry", "anime", "answer", "antigravity", "anydesk", "anyone",
    "apex", "apple", "apply", "apps", "archive", "area", "args", "armor", "array", "arrow",
    "asset", "async", "atlas", "attack", "audio", "audit", "aula", "auth", "auto", "await",
    "away", "awesome", "back", "backup", "badge", "balance", "band", "bank", "base", "bash",
    "basic", "batch", "battery", "battle", "beats", "became", "become", "been", "before",
    "begin", "being", "below", "bench", "best", "beta", "better", "between", "beyond", "bill",
    "binary", "bind", "bios", "black", "ble", "block", "blog", "blue", "blur", "board",
    "body", "bold", "book", "boost", "boot", "border", "boss", "both", "bottom", "bound",
    "branch", "brand", "break", "brief", "bright", "bring", "broad", "broken", "browser",
    "brush", "budget", "buff", "buffer", "build", "built", "bundle", "burn", "burst", "button",
    "byte", "cache", "call", "calm", "came", "camera", "cancel", "canvas", "card", "care",
    "cargo", "carry", "case", "cast", "catch", "cause", "cell", "center", "chain", "chair",
    "change", "channel", "char", "charge", "chart", "chat", "chatgpt", "cheap", "check",
    "child", "chip", "choice", "choose", "chrome", "chunk", "cinema", "claim", "clan", "class",
    "claude", "clean", "clear", "click", "client", "clip", "clippy", "clock", "clone", "close",
    "cloud", "club", "cluster", "code", "codex", "cold", "collect", "color", "column", "come",
    "commit", "common", "compact", "compare", "compile", "config", "connect", "console",
    "const", "contact", "content", "context", "control", "convert", "cookie", "cool", "copy",
    "core", "corsair", "cost", "could", "count", "course", "cover", "craft", "crash", "create",
    "credit", "crew", "critic", "cross", "crowd", "crypto", "ctrl", "cube", "curl", "current",
    "cursor", "custom", "cycle", "daily", "damage", "dark", "dash", "data", "date", "dead",
    "deal", "debug", "decide", "deep", "default", "define", "delay", "delete", "delta", "demo",
    "deny", "deploy", "depth", "design", "desk", "desktop", "detail", "detect", "device",
    "dialog", "dict", "diff", "digit", "direct", "direct2d", "directwrite", "dirty", "disable",
    "discord", "disk", "display", "dist", "docker", "docs", "domain", "done", "dongle", "door",
    "dota", "double", "down", "draft", "drag", "draw", "dream", "drive", "driver", "drop",
    "dual", "dualsense", "dump", "dust", "duty", "dynamic", "each", "early", "earn", "earth",
    "ease", "east", "easy", "edge", "edit", "editor", "effect", "effort", "egoist", "eight",
    "either", "else", "email", "embed", "empty", "enable", "encode", "engine", "enough",
    "enter", "entry", "enum", "equal", "error", "escape", "even", "event", "ever", "every",
    "evil", "exact", "exam", "excel", "exec", "exist", "exit", "expand", "expect", "expert",
    "export", "extra", "face", "fact", "factor", "fail", "fair", "fake", "fall", "false",
    "family", "famous", "farm", "fast", "fatal", "fault", "favor", "feature", "feed", "feel",
    "fetch", "field", "fight", "figure", "file", "fill", "film", "filter", "final", "find",
    "fine", "finish", "fire", "firm", "firmware", "first", "five", "fixed", "flag", "flash",
    "flat", "flex", "flight", "flip", "float", "flow", "fluid", "flush", "flyout", "focus",
    "fold", "folder", "follow", "font", "food", "foot", "force", "fork", "form", "format",
    "fortnite", "forum", "found", "four", "frame", "free", "fresh", "friend", "from", "front",
    "full", "func", "future", "gain", "game", "games", "gaming", "gate", "gatt", "gear",
    "gemini", "general", "genre", "ghost", "gift", "girl", "github", "gitlab", "give", "glad",
    "glass", "glitch", "global", "glow", "goal", "gold", "good", "google", "grab", "grade",
    "gram", "graph", "gray", "great", "green", "grid", "grind", "grip", "ground", "group",
    "grow", "guard", "guess", "guest", "guide", "guild", "habit", "hack", "half", "hall",
    "hand", "handle", "hang", "happy", "hard", "harm", "hash", "hate", "have", "head",
    "header", "health", "hear", "heart", "heat", "heavy", "hello", "help", "here", "hero",
    "hidden", "hide", "high", "hint", "hire", "history", "hold", "hole", "home", "hook",
    "hope", "host", "hotfix", "hotkey", "hour", "house", "hover", "html", "http", "https",
    "huge", "human", "humor", "hunt", "hurt", "hybrid", "hyperx", "icon", "idea", "ideal",
    "idle", "ignore", "image", "impact", "impl", "import", "imho", "inbox", "inch", "index",
    "info", "init", "inline", "inner", "input", "insert", "inside", "install", "intel",
    "intent", "into", "intro", "invite", "iron", "issue", "item", "iter", "java", "jest",
    "join", "joint", "joke", "json", "judge", "jump", "june", "just", "keep", "kernel",
    "keychron", "kick", "kill", "kind", "king", "kino", "kiss", "know", "known", "kotlin",
    "label", "lack", "lady", "lagom", "lambda", "lamzu", "land", "lang", "large", "last",
    "late", "later", "launch", "layer", "layout", "lazy", "lead", "leaf", "leak", "lean",
    "learn", "least", "leave", "left", "legal", "less", "lesson", "letter", "level", "liar",
    "life", "lift", "light", "like", "lime", "limit", "line", "link", "linux", "list",
    "lite", "live", "load", "local", "lock", "logic", "login", "logitech", "logo", "long",
    "look", "loop", "loot", "lord", "lose", "loss", "lost", "loud", "love", "luck", "lucky",
    "lunch", "machine", "macos", "macro", "made", "magic", "mail", "main", "major", "make",
    "maker", "male", "mall", "manage", "manual", "many", "march", "mark", "market", "mask",
    "mass", "master", "match", "mate", "math", "matrix", "matter", "maybe", "meal", "mean",
    "media", "medium", "meet", "member", "memory", "menu", "merge", "mesh", "meta", "metal",
    "meter", "method", "metric", "micro", "middle", "might", "mild", "mile", "milk", "mind",
    "mine", "minecraft", "mini", "minor", "minus", "minute", "mirror", "miss", "mixed",
    "mobile", "mock", "mode", "model", "modern", "modify", "module", "moment", "money",
    "monitor", "month", "mood", "moon", "more", "morning", "most", "mostly", "mother",
    "motion", "motor", "mount", "mouse", "move", "movie", "much", "multi", "music", "must",
    "mute", "mutex", "name", "narrow", "native", "near", "neat", "neck", "need", "nerf",
    "nest", "never", "news", "next", "nice", "nick", "night", "nine", "node", "noise", "none",
    "normal", "north", "note", "notice", "null", "number", "nvidia", "object", "obtain",
    "occur", "ocean", "offer", "office", "often", "okay", "once", "online", "only", "onto",
    "open", "openai", "opera", "option", "oracle", "orange", "order", "origin", "other",
    "ought", "outer", "output", "over", "overwatch", "owner", "pack", "packet", "page",
    "pain", "paint", "pair", "panel", "panic", "paper", "parent", "park", "parse", "parser",
    "part", "party", "pass", "paste", "patch", "path", "pause", "peace", "peak", "peer",
    "pencil", "people", "percent", "perfect", "perf", "period", "permit", "person", "phase",
    "phone", "photo", "piano", "pick", "piece", "pilot", "ping", "pink", "pipe", "pixel",
    "place", "plain", "plan", "plane", "planet", "plant", "plate", "play", "player",
    "please", "plugin", "plus", "pocket", "poem", "poet", "point", "policy", "poll", "pool",
    "poor", "popup", "port", "portal", "post", "poster", "potato", "pound", "power", "pray",
    "prefix", "press", "pretty", "price", "pride", "prime", "print", "prior", "private",
    "prize", "probe", "problem", "proc", "process", "prod", "product", "profile", "profit",
    "program", "project", "promise", "prompt", "proof", "proper", "proto", "proud", "prove",
    "proxy", "public", "publish", "pubg", "pull", "pulse", "pump", "punch", "pure", "purple",
    "push", "python", "quad", "quality", "query", "quest", "queue", "quick", "quiet", "quit",
    "quite", "quote", "race", "radio", "radeon", "rage", "raid", "rail", "rain", "raise",
    "random", "range", "rank", "rapid", "rare", "rate", "rather", "ratio", "razer", "react",
    "read", "reader", "ready", "real", "really", "reason", "rebase", "reboot", "recall",
    "recent", "record", "reddit", "redis", "reduce", "refer", "refresh", "region", "relay",
    "release", "reload", "remain", "remote", "remove", "render", "repair", "repeat", "reply",
    "report", "repo", "request", "reset", "resize", "resolve", "rest", "result", "resume",
    "retail", "retain", "retry", "return", "reveal", "review", "reward", "rhythm", "rich",
    "ride", "right", "ring", "rise", "risk", "river", "road", "robot", "rock", "role", "roll",
    "roof", "room", "root", "rope", "rough", "round", "route", "router", "royal", "ruby",
    "rule", "runner", "rush", "rust", "rustdesk", "safe", "safety", "said", "sail", "sake",
    "sale", "salt", "same", "sample", "sand", "save", "scale", "scan", "scene", "schema",
    "scheme", "school", "scope", "score", "screen", "script", "scroll", "search", "season",
    "seat", "second", "secret", "section", "secure", "seed", "seek", "seem", "select", "self",
    "sell", "send", "sense", "sensor", "sent", "serde", "series", "server", "service",
    "session", "setup", "seven", "several", "shade", "shadow", "shake", "shall", "shape",
    "share", "sharp", "sheet", "shelf", "shell", "shift", "shine", "ship", "shirt", "shock",
    "shoe", "shoot", "shop", "short", "shot", "should", "shout", "show", "shut", "sick",
    "side", "sight", "sign", "signal", "silent", "silk", "silver", "simple", "since", "sing",
    "single", "sink", "site", "size", "skill", "skin", "skip", "sleep", "slice", "slide",
    "slight", "slim", "slip", "slot", "slow", "small", "smart", "smell", "smile", "smoke",
    "smooth", "snap", "snow", "soap", "social", "socket", "soft", "soil", "solar", "sold",
    "solid", "solo", "solve", "some", "song", "soon", "sorry", "sort", "soul", "sound",
    "source", "south", "space", "span", "spare", "spark", "speak", "spec", "speed", "spell",
    "spend", "spent", "spin", "spirit", "split", "spoke", "spoon", "sport", "spot", "spray",
    "spread", "spring", "square", "stable", "stack", "staff", "stage", "stand", "star",
    "start", "stash", "state", "static", "status", "stay", "steady", "steam", "steel",
    "steelseries", "step", "stick", "still", "stock", "stone", "stood", "stop", "store",
    "storm", "story", "stream", "street", "stress", "strict", "strike", "string", "strip",
    "stroke", "strong", "struct", "study", "stuff", "style", "submit", "sudo", "sugar",
    "suit", "summer", "summit", "sunday", "super", "supply", "support", "sure", "surface",
    "surge", "survey", "swap", "sweet", "swim", "swing", "switch", "switcher", "symbol",
    "sync", "system", "table", "tablet", "tackle", "tail", "take", "tale", "talk", "tall",
    "tank", "tape", "target", "task", "taste", "team", "tear", "tech", "telegram", "tell",
    "temp", "tend", "term", "test", "text", "thank", "thanks", "that", "their", "them",
    "theme", "then", "theory", "there", "these", "they", "thick", "thin", "thing", "think",
    "third", "this", "those", "though", "thread", "three", "threw", "throw", "thumb", "thus",
    "ticket", "tidy", "tight", "tile", "till", "time", "timer", "tiny", "title", "today",
    "toggle", "token", "told", "toml", "tone", "tongue", "tonight", "tool", "tools",
    "tooltip", "tooth", "topic", "total", "touch", "tough", "tour", "toward", "tower",
    "town", "trace", "track", "trade", "train", "trait", "trans", "trash", "travel", "tray",
    "treat", "tree", "trend", "trial", "trick", "tried", "trigger", "trim", "trip", "true",
    "trust", "truth", "tube", "tune", "turbo", "turn", "tutor", "twice", "twin", "twitch",
    "type", "typing", "ubuntu", "ugly", "ultra", "unable", "uncle", "under", "undo", "unit",
    "unity", "unless", "unlike", "unlock", "until", "update", "upload", "upon", "upper",
    "upset", "urban", "urge", "usage", "used", "user", "usual", "utf8", "util", "utils",
    "valid", "value", "valve", "vector", "vendor", "verify", "version", "versus", "very",
    "video", "view", "viper", "virtual", "virus", "visit", "visual", "vite", "voice",
    "void", "volume", "vote", "vscode", "wait", "wake", "walk", "wall", "wallet", "want",
    "warm", "warn", "warning", "wash", "waste", "watch", "water", "wave", "weak", "wealth",
    "weapon", "wear", "weather", "week", "weight", "weird", "welcome", "well", "went",
    "were", "west", "what", "wheel", "when", "where", "which", "while", "white", "whole",
    "whom", "whose", "wide", "widget", "width", "wife", "wild", "will", "win32", "wind",
    "window", "windows", "wine", "wing", "winner", "winter", "wire", "wired", "wireless",
    "wise", "wish", "with", "within", "without", "woman", "women", "wonder", "wood", "word",
    "work", "worker", "world", "worry", "worse", "worst", "worth", "would", "wound", "wrap",
    "write", "writer", "wrong", "wrote", "xbox", "yaml", "yandex", "yard", "yeah", "year",
    "yellow", "young", "your", "yours", "youtube", "zero", "zone", "zoom",
];

const RUSSIAN_CORE: &[&str] = &[
    // Базовые короткие и частые русские слова (включая слова с ж/э/х/ъ/б/ю/ё для fallback без COM)
    "а", "без", "бл", "блин", "более", "больше", "будет", "буду", "будем", "будешь", "бы",
    "был", "была", "были", "было", "быть", "в", "вам", "вами", "вас", "ваш", "ваша", "ваше",
    "ваши", "вдруг", "ведь", "весь", "вечер", "взял", "взять", "видел", "видео", "видно",
    "вместе", "вниз", "во", "вон", "вообще", "вопрос", "вот", "вперед", "время", "все", "всё",
    "всегда", "всего", "всем", "всех", "всю", "вся", "вчера", "вы", "где", "год", "года",
    "году", "говорю", "говорит", "готов", "готова", "готово", "да", "давай", "давайте",
    "давно", "даже", "дал", "далеко", "дальше", "дам", "данные", "дать", "два", "две", "двух",
    "дел", "дела", "делай", "делать", "делаю", "дело", "день", "деньги", "держи", "для", "до",
    "добра", "добро", "доброе", "добрый", "документ", "долго", "дом", "дома", "домой",
    "достаточно", "друг", "другая", "другие", "другое", "другой", "думал", "думаю", "е", "его",
    "еду", "её", "ее", "ей", "если", "есть", "ещё", "еще", "ж", "ждать", "жду", "же", "жесть",
    "жизнь", "жить", "за", "забыл", "завтра", "задача", "задачи", "закрой", "зачем", "здесь",
    "здравствуй", "здравствуйте", "знает", "знаю", "и", "игра", "играть", "игр", "игры",
    "идёт", "идет", "иди", "иду", "из", "или", "им", "именно", "имя", "иногда", "итог", "их",
    "к", "каждый", "кажется", "как", "какая", "какие", "какой", "какое", "кнопка", "ко",
    "когда", "кого", "код", "конечно", "комп", "конец", "короче", "кто", "куда", "ладно",
    "легко", "лет", "ли", "либо", "лишь", "лучше", "люблю", "люди", "мало", "меня", "место", "мир", "мира",
    "мне", "мной", "много", "мог", "могу", "может", "можно", "мой", "моя", "моё", "мое",
    "мои", "мы", "на", "над", "надо", "назад", "напиши", "например", "нас", "начать", "наш",
    "наша", "наше", "наши", "не", "него", "нее", "неё", "ней", "нельзя", "нем", "нём", "нибудь",
    "немного", "нет", "ни", "никогда", "никто", "ним", "них", "ничего", "но", "новая",
    "новое", "новый", "нормально", "норм", "ночь", "ну", "нужен", "нужна", "нужно", "нужны",
    "о", "об", "оба", "обнови", "обычно", "один", "одна", "одно", "ок", "окей", "окно", "он",
    "она", "они", "оно", "опять", "от", "ответ", "откуда", "открой", "отлично", "очень",
    "память", "панель", "папка", "парень", "первый", "переделай", "перепроверь", "пж",
    "пиши", "плохо", "по", "погоди", "под", "подожди", "подумай", "пожалуйста", "позже",
    "пойду", "пока", "покажи", "понял", "поняла", "понятно", "пора", "после", "последний",
    "посмотри", "потом", "потому", "почти", "почему", "пошли", "правда", "правильно",
    "при", "привет", "приди", "пример", "причём", "про", "проблема", "проверь", "программа",
    "проект", "просто", "против", "прям", "прямо", "пусть", "работа", "работает", "работать",
    "раз", "раскладка", "реально", "ребята", "с", "сам", "сама", "сами", "само", "самый",
    "сделай", "сделал", "сделала", "себя", "себе", "сегодня", "сейчас", "серьезно",
    "серьёзно", "сеть", "система", "скажи", "сказал", "сколько", "скоро", "следующий",
    "слишком", "слово", "сложно", "слушай", "смотри", "сначала", "снова", "со", "совсем",
    "согласен", "согласна", "сохрани", "спасибо", "спс", "сразу", "стало", "старый",
    "стоит", "супер", "сюда", "так", "также", "таки", "такая", "такие", "такой", "такое", "там",
    "тебя", "тебе", "текст", "тема", "теперь", "то", "тобой", "тогда", "того", "тоже",
    "только", "том", "тому", "топ", "тот", "точно", "трей", "три", "тут", "ты", "у",
    "убери", "уже", "узнать", "установи", "утро", "файл", "файлы", "хватит", "хорошо",
    "хотел", "хочу", "хоть", "хотя", "хуже", "чего", "чем", "через", "что", "чтоб", "чтобы",
    "чуть", "щас", "экрана", "экран", "эт", "эта", "эти", "этим", "этих", "это", "этого",
    "этом", "этому", "эту", "я", "язык",
];

fn en_set() -> &'static HashSet<&'static str> {
    static EN: OnceLock<HashSet<&'static str>> = OnceLock::new();
    EN.get_or_init(|| ENGLISH_CORE.iter().copied().collect())
}

fn en_sorted() -> &'static Vec<&'static str> {
    static EN_SORTED: OnceLock<Vec<&'static str>> = OnceLock::new();
    EN_SORTED.get_or_init(|| {
        let mut v: Vec<&'static str> = ENGLISH_CORE.to_vec();
        v.sort_unstable();
        v.dedup();
        v
    })
}

fn ru_set() -> &'static HashSet<&'static str> {
    static RU: OnceLock<HashSet<&'static str>> = OnceLock::new();
    RU.get_or_init(|| RUSSIAN_CORE.iter().copied().collect())
}

/// Проверяет наличие слова во встроенном словаре английских, IT и игровых слов.
pub fn in_builtin_en(lower: &str) -> bool {
    en_set().contains(lower)
}

/// Возвращает `true`, если во встроенном словаре есть слово строго длиннее `lower`, начинающееся с `lower`
/// (защита незаконченных английских слов вроде `chro` → `chrome`, `ult` → `ultra`, `disc` → `discord` при паузе).
/// Работает за `O(log N)` через бинарный поиск по кэшированному отсортированному лексикону.
pub fn is_builtin_en_prefix(lower: &str) -> bool {
    if lower.is_empty() || !lower.is_ascii() {
        return false;
    }
    let list = en_sorted();
    let idx = list.partition_point(|&w| w <= lower);
    list.get(idx)
        .is_some_and(|w| w.len() > lower.len() && w.starts_with(lower))
}

/// Проверяет наличие слова в базовом ядре русских слов.
pub fn in_builtin_ru(lower: &str) -> bool {
    ru_set().contains(lower)
}

/// Фонотактическая эвристика английского слова: отсекает очевидную абракадабру на латинице
/// (`ghbdtn`, `cjukfcty`, `rfr`, `ytrewq`) без использования нейросети.
pub fn looks_plausible_en(lower: &str) -> bool {
    if in_builtin_en(lower) {
        return true;
    }
    let chars: Vec<char> = lower.chars().collect();
    if chars.len() < 2 || !chars.iter().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    // В английском (кроме коротких аббревиатур, уже попавших в словарь) должна быть гласная.
    let has_vowel = chars.iter().any(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y'));
    if !has_vowel {
        return false;
    }
    // Запрет грубых невозможных сочетаний для обычных английских слов
    const IMPOSSIBLE_EN: &[&str] = &[
        "ghb", "ghj", "cj", "cjk", "jkf", "jkl", "ytr", "zxc", "qaz", "wsx", "edc", "fgh",
        "gbd", "tnk", "dtn", "kpf", "vbh", "njn", "gtht", "ghjd", "jnm", "xnj", "rfr",
    ];
    if IMPOSSIBLE_EN.iter().any(|pat| lower.contains(pat)) {
        return false;
    }
    // Не бывает 4+ согласных подряд в начале слова
    let is_v = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    let mut cons_run = 0;
    for (idx, &ch) in chars.iter().enumerate() {
        if is_v(ch) {
            cons_run = 0;
        } else {
            cons_run += 1;
            if (idx < 3 && cons_run >= 4) || cons_run >= 6 {
                return false;
            }
        }
    }
    true
}

/// Базовая фонотактическая проверка русского слова (допускает одиночный внутренний дефис `-`).
pub fn looks_plausible_ru(lower: &str) -> bool {
    if in_builtin_ru(lower) {
        return true;
    }
    if lower.contains('-') {
        let mut parts = lower.split('-');
        let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        return !a.is_empty() && !b.is_empty() && looks_plausible_ru(a) && looks_plausible_ru(b);
    }
    let Some(first) = lower.chars().next() else {
        return false;
    };
    if !lower.chars().all(is_russian_letter) {
        return false;
    }
    // Ъ/Ь/Ы не могут начинать слово в русском языке
    if matches!(first, 'ъ' | 'ь' | 'ы') {
        return false;
    }
    if lower.contains("йй") || lower.contains("ъъ") || lower.contains("ьь") || lower.contains("ыы") {
        return false;
    }
    // Кроме кратких предлогов из словаря (в, к, с), в русском слове есть гласная.
    lower.chars().any(|c| {
        matches!(c, 'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я')
    })
}
