//! Every model provider Breakpoint can use: hosted APIs with a key, local servers, and accounts the user
//! already has (signed in through the vendor's own tool, so there is no API key to fund).

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// OpenAI Chat Completions, which most providers speak.
    OpenAi,
    /// Anthropic's native Messages API.
    Anthropic,
    /// A ChatGPT plan through a warm `codex app-server`.
    Codex,
    /// The Gemini CLI signed in with a Google account.
    GeminiCli,
    /// OpenCode with whatever providers the user set up in it.
    OpenCode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Auth {
    /// An API key, kept in the OS keychain.
    Key,
    /// An API key, or "Sign in" in the browser (OAuth PKCE) which creates one.
    KeyOrOAuth,
    /// A GitHub token: from the signed-in `gh` CLI, or a pasted personal access token.
    GitHub,
    /// Signed in through a vendor CLI.
    Account,
    /// Nothing: a server on this machine.
    None,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: Kind,
    pub auth: Auth,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub fast_model: &'static str,
    pub env_key: &'static str,
    pub key_url: &'static str,
    /// The command that signs in, for account providers.
    pub sign_in: &'static str,
    /// The CLI executable, for account providers.
    pub exe: &'static str,
    pub install: &'static str,
    /// Offers `/audio/transcriptions`, so voice can reuse its key.
    pub transcribes: bool,
    pub note: &'static str,
}

const fn p(
    id: &'static str,
    label: &'static str,
    group: &'static str,
    kind: Kind,
    auth: Auth,
    base_url: &'static str,
    default_model: &'static str,
    fast_model: &'static str,
    env_key: &'static str,
    key_url: &'static str,
) -> ProviderInfo {
    ProviderInfo {
        id,
        label,
        group,
        kind,
        auth,
        base_url,
        default_model,
        fast_model,
        env_key,
        key_url,
        sign_in: "",
        exe: "",
        install: "",
        transcribes: false,
        note: "",
    }
}

pub fn all() -> Vec<ProviderInfo> {
    use Auth::*;
    use Kind::*;
    let mut list = vec![
        ProviderInfo {
            transcribes: true,
            note: "GPT models with vision and tool calling. Also powers voice transcription.",
            ..p("openai", "OpenAI", "API key", OpenAi, Key, "https://api.openai.com/v1", "gpt-4.1", "gpt-4.1-mini",
                "OPENAI_API_KEY", "https://platform.openai.com/api-keys")
        },
        ProviderInfo {
            note: "Claude through the native Messages API, with streamed tool calls.",
            ..p("anthropic", "Anthropic Claude", "API key", Anthropic, Key, "https://api.anthropic.com/v1",
                "claude-sonnet-5-5", "claude-haiku-5-5", "ANTHROPIC_API_KEY", "https://platform.claude.com/settings/keys")
        },
        ProviderInfo {
            note: "Free tier available from Google AI Studio.",
            ..p("gemini", "Google Gemini", "API key", OpenAi, Key,
                "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-2.5-flash", "gemini-2.5-flash-lite",
                "GEMINI_API_KEY", "https://aistudio.google.com/apikey")
        },
        ProviderInfo {
            note: "Hundreds of models behind one key. Sign in with your OpenRouter account, no copy-paste.",
            ..p("openrouter", "OpenRouter", "API key", OpenAi, KeyOrOAuth, "https://openrouter.ai/api/v1",
                "anthropic/claude-sonnet-5-5", "google/gemini-2.5-flash", "OPENROUTER_API_KEY",
                "https://openrouter.ai/keys")
        },
        p("xai", "xAI Grok", "API key", OpenAi, Key, "https://api.x.ai/v1", "grok-4", "grok-4-fast",
          "XAI_API_KEY", "https://console.x.ai"),
        ProviderInfo {
            transcribes: true,
            note: "Very fast inference. Also offers fast Whisper transcription.",
            ..p("groq", "Groq", "API key", OpenAi, Key, "https://api.groq.com/openai/v1",
                "qwen/qwen3.8-27b", "qwen/qwen3.8-27b",
                "GROQ_API_KEY", "https://console.groq.com/keys")
        },
        ProviderInfo {
            note: "DeepSeek Flash reads screenshots and calls tools at a low price. (DeepSeek V4 Pro can't see images.)",
            ..p("deepseek", "DeepSeek", "API key", OpenAi, Key, "https://api.deepseek.com",
                "deepseek-flash", "deepseek-flash", "DEEPSEEK_API_KEY", "https://platform.deepseek.com/api_keys")
        },
        p("mistral", "Mistral", "API key", OpenAi, Key, "https://api.mistral.ai/v1", "mistral-medium-latest",
          "mistral-small-latest", "MISTRAL_API_KEY", "https://console.mistral.ai/api-keys"),
        p("together", "Together AI", "API key", OpenAi, Key, "https://api.together.xyz/v1",
          "Qwen/Qwen2.5-VL-72B-Instruct", "", "TOGETHER_API_KEY", "https://api.together.ai/settings/api-keys"),
        p("fireworks", "Fireworks AI", "API key", OpenAi, Key, "https://api.fireworks.ai/inference/v1",
          "accounts/fireworks/models/qwen2p5-vl-32b-instruct", "", "FIREWORKS_API_KEY",
          "https://fireworks.ai/account/api-keys"),
        ProviderInfo {
            note: "Free GitHub Models with your GitHub account. Uses the signed-in `gh` CLI, or paste a token with models:read.",
            install: "Install GitHub CLI, then run: gh auth login",
            sign_in: "gh auth login",
            exe: "gh",
            ..p("github", "GitHub Models", "Your account", OpenAi, GitHub, "https://models.github.ai/inference",
                "openai/gpt-4.1", "openai/gpt-4.1-mini", "GITHUB_TOKEN", "https://github.com/settings/tokens")
        },
        ProviderInfo {
            note: "Your ChatGPT Plus / Pro / Business plan through OpenAI's Codex CLI. No API key.",
            sign_in: "codex login",
            exe: "codex",
            install: "npm i -g @openai/codex",
            ..p("chatgpt", "ChatGPT plan (Codex)", "Your account", Codex, Account, "", "", "", "", "")
        },
        ProviderInfo {
            note: "Your Google account through the Gemini CLI (free tier). Slower: one CLI run per step.",
            sign_in: "gemini",
            exe: "gemini",
            install: "npm i -g @google/gemini-cli",
            ..p("gemini-cli", "Google account (Gemini CLI)", "Your account", GeminiCli, Account, "", "", "", "", "")
        },
        ProviderInfo {
            note: "Any provider you set up in OpenCode. Pick a model as provider/model.",
            sign_in: "opencode auth login",
            exe: "opencode",
            install: "npm i -g opencode-ai",
            ..p("opencode", "OpenCode", "Your account", OpenCode, Account, "", "", "", "", "")
        },
        ProviderInfo {
            note: "Runs on this computer. Nothing leaves it. Try qwen2.5vl:7b or gemma3.",
            ..p("ollama", "Ollama (local)", "On this computer", OpenAi, None, "http://localhost:11434/v1",
                "qwen3-vl:4b", "", "", "https://ollama.com/download")
        },
        ProviderInfo {
            note: "Runs on this computer. Load a vision model in LM Studio and start its server.",
            ..p("lmstudio", "LM Studio (local)", "On this computer", OpenAi, None, "http://localhost:1234/v1",
                "local-model", "", "", "https://lmstudio.ai")
        },
        ProviderInfo {
            note: "Any OpenAI-compatible server: vLLM, LiteLLM, Azure OpenAI proxy, DeepInfra…",
            ..p("custom", "Custom (OpenAI-compatible)", "On this computer", OpenAi, Key, "", "", "", "", "")
        },
    ];
    list.shrink_to_fit();
    list
}

pub fn get(id: &str) -> ProviderInfo {
    all().into_iter().find(|p| p.id == id).unwrap_or_else(|| all().remove(0))
}

/// Where the CLI for an account provider is, if installed.
pub fn find_exe(info: &ProviderInfo) -> Option<std::path::PathBuf> {
    if info.exe.is_empty() {
        return None;
    }
    which::which(info.exe).ok()
}
