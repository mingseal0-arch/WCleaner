use crate::duplicates::{delete_paths, path_size_cancellable, DeleteMode, DeleteSummary};
use crate::i18n::Lang;
use crate::path_expander::PathExpander;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AiCacheKind {
    AiTools,
    AiModelsAndGpu,
    PackageManagers,
    BuildArtifacts,
    AiTempFiles,
}

impl AiCacheKind {
    pub fn label(self, lang: Lang) -> &'static str {
        match (lang, self) {
            (Lang::ZhCn, Self::AiTools) => "AI 客户端与编程助手缓存",
            (Lang::ZhCn, Self::AiModelsAndGpu) => "AI 模型、推理与 GPU 缓存",
            (Lang::ZhCn, Self::PackageManagers) => "开发包管理器缓存 (pip/uv/npm/cargo)",
            (Lang::ZhCn, Self::BuildArtifacts) => "项目编译产物缓存 (target/obj/cache)",
            (Lang::ZhCn, Self::AiTempFiles) => "AI 与开发临时文件 (*.tmp/*.bak/*.log)",
            (Lang::EnUs, Self::AiTools) => "AI Apps & Coding Assistants",
            (Lang::EnUs, Self::AiModelsAndGpu) => "AI Models, Inference & GPU Caches",
            (Lang::EnUs, Self::PackageManagers) => "Package Manager Caches (pip/uv/npm/cargo)",
            (Lang::EnUs, Self::BuildArtifacts) => "Project Build Caches (target/obj/cache)",
            (Lang::EnUs, Self::AiTempFiles) => "AI & Dev Temp Files (*.tmp/*.bak/*.log)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCacheItem {
    pub id: String,
    pub name_zh: String,
    pub name_en: String,
    pub desc_zh: String,
    pub desc_en: String,
    pub kind: AiCacheKind,
    pub path: PathBuf,
    pub size: u64,
    pub default_selected: bool,
}

impl AiCacheItem {
    pub fn display_name(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => &self.name_zh,
            Lang::EnUs => &self.name_en,
        }
    }

    pub fn display_desc(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => &self.desc_zh,
            Lang::EnUs => &self.desc_en,
        }
    }
}

struct BuiltinAiTarget {
    name_zh: &'static str,
    name_en: &'static str,
    desc_zh: &'static str,
    desc_en: &'static str,
    kind: AiCacheKind,
    raw_paths: &'static [&'static str],
    default_selected: bool,
}

const BUILTIN_TARGETS: &[BuiltinAiTarget] = &[
    BuiltinAiTarget {
        name_zh: "国产 AI 编程代理过程文件（CodeBuddy / Qoder / Trae CN / iFlow / Qwen / Kimi / Lingma）",
        name_en: "Chinese AI Coding Agent Process Files",
        desc_zh: "国产 AI 编程助手与 CLI 产生的调试日志、遥测、Shell 快照、文件历史与临时文件（不删账号与对话）。",
        desc_en: "Debug logs, telemetry, snapshots, file history, and temp files for Chinese AI coding agents.",
        kind: AiCacheKind::AiTempFiles,
        raw_paths: &[
            r"%UserProfile%\.codebuddy\logs",
            r"%UserProfile%\.codebuddy\log",
            r"%UserProfile%\.codebuddy\cache",
            r"%UserProfile%\.codebuddy\caches",
            r"%UserProfile%\.codebuddy\tmp",
            r"%UserProfile%\.codebuddy\temp",
            r"%UserProfile%\.codebuddy\debug",
            r"%UserProfile%\.codebuddy\telemetry",
            r"%UserProfile%\.codebuddy\snapshots",
            r"%UserProfile%\.codebuddy\shell-snapshots",
            r"%UserProfile%\.codebuddy\paste-cache",
            r"%UserProfile%\.codebuddy\file-history",
            r"%UserProfile%\.codebuddy\todos",
            r"%UserProfile%\.trae\logs",
            r"%UserProfile%\.trae\cache",
            r"%UserProfile%\.trae\tmp",
            r"%UserProfile%\.trae-cn\logs",
            r"%UserProfile%\.trae-cn\cache",
            r"%UserProfile%\.trae-cn\tmp",
            r"%UserProfile%\.marscode\logs",
            r"%UserProfile%\.marscode\cache",
            r"%UserProfile%\.marscode\tmp",
            r"%UserProfile%\.qoder\logs",
            r"%UserProfile%\.qoder\cache",
            r"%UserProfile%\.qoder\tmp",
            r"%UserProfile%\.qoder\debug",
            r"%UserProfile%\.lingma\tmp",
            r"%UserProfile%\.lingma\debug",
            r"%UserProfile%\.comate\tmp",
            r"%UserProfile%\.comate\debug",
            r"%UserProfile%\.codegeex\tmp",
            r"%UserProfile%\.codegeex\debug",
            r"%UserProfile%\.codearts\logs",
            r"%UserProfile%\.codearts\cache",
            r"%UserProfile%\.codearts\tmp",
            r"%UserProfile%\.iflow\debug",
            r"%UserProfile%\.iflow\telemetry",
            r"%UserProfile%\.iflow\shell-snapshots",
            r"%UserProfile%\.iflow\file-history",
            r"%UserProfile%\.qwen\debug",
            r"%UserProfile%\.qwen\telemetry",
            r"%UserProfile%\.qwen\shell-snapshots",
            r"%UserProfile%\.qwen\file-history",
            r"%UserProfile%\.kimi\logs",
            r"%UserProfile%\.kimi\cache",
            r"%UserProfile%\.kimi\tmp",
            r"%UserProfile%\.kimi\debug",
            r"%UserProfile%\.kimi\telemetry",
            r"%UserProfile%\.minimax\logs",
            r"%UserProfile%\.minimax\cache",
            r"%UserProfile%\.minimax\tmp",
            r"%LocalAppData%\Temp\workbuddy*",
            r"%LocalAppData%\Temp\codebuddy*",
            r"%LocalAppData%\Temp\trae*",
            r"%LocalAppData%\Temp\qoder*",
            r"%LocalAppData%\Temp\lingma*",
            r"%LocalAppData%\Temp\comate*",
            r"%LocalAppData%\Temp\doubao*",
            r"%LocalAppData%\Temp\yuanbao*",
            r"%LocalAppData%\Temp\iflow*",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "国产 AI 桌面与创作工具缓存（剪映 / 腾讯 ima / 扣子 / 即梦 / 秘塔 / 海螺 / 跃问）",
        name_en: "Chinese AI Desktop & Creative App Caches",
        desc_zh: "剪映 AI 视频缓存/代理缓存/日志，及腾讯 ima、扣子、即梦、秘塔、海螺、天工、万知等客户端的网页与 GPU 缓存。",
        desc_en: "Caches and logs for JianyingPro, Tencent ima, Coze, Jimeng, Metaso, Hailuo, Tiangong, and Wanzhi.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%LocalAppData%\JianyingPro\User Data\Cache",
            r"%LocalAppData%\JianyingPro\User Data\Log",
            r"%LocalAppData%\JianyingPro\User Data\Temp",
            r"%LocalAppData%\Tencent\ima\Cache",
            r"%LocalAppData%\Tencent\ima\Code Cache",
            r"%LocalAppData%\Tencent\ima\GPUCache",
            r"%LocalAppData%\Tencent\ima\logs",
            r"%AppData%\ima\Cache",
            r"%AppData%\ima\Code Cache",
            r"%AppData%\ima\GPUCache",
            r"%AppData%\ima\logs",
            r"%AppData%\Coze\Cache",
            r"%AppData%\Coze\Code Cache",
            r"%AppData%\Coze\GPUCache",
            r"%AppData%\Coze\logs",
            r"%LocalAppData%\Coze\Cache",
            r"%LocalAppData%\Coze\logs",
            r"%AppData%\Jimeng\Cache",
            r"%AppData%\Jimeng\GPUCache",
            r"%AppData%\Jimeng\logs",
            r"%LocalAppData%\Jimeng\Cache",
            r"%AppData%\Metaso\Cache",
            r"%AppData%\Metaso\GPUCache",
            r"%AppData%\Metaso\logs",
            r"%AppData%\Tiangong\Cache",
            r"%AppData%\Tiangong\GPUCache",
            r"%AppData%\Tiangong\logs",
            r"%AppData%\MiniMax\Cache",
            r"%AppData%\MiniMax\GPUCache",
            r"%AppData%\MiniMax\logs",
            r"%AppData%\Hailuo\Cache",
            r"%AppData%\Hailuo\GPUCache",
            r"%AppData%\Hailuo\logs",
            r"%AppData%\StepFun\Cache",
            r"%AppData%\StepFun\GPUCache",
            r"%AppData%\StepFun\logs",
            r"%AppData%\Yuewen\Cache",
            r"%AppData%\Yuewen\logs",
            r"%AppData%\Wanzhi\Cache",
            r"%AppData%\Wanzhi\logs",
            r"%AppData%\SenseChat\Cache",
            r"%AppData%\SenseChat\logs",
            r"%AppData%\DSH Desktop\Cache",
            r"%AppData%\DSH Desktop\Code Cache",
            r"%AppData%\DSH Desktop\GPUCache",
            r"%AppData%\DSH Desktop\logs",
            r"%AppData%\MarsCode\Cache",
            r"%AppData%\MarsCode\Code Cache",
            r"%AppData%\MarsCode\GPUCache",
            r"%AppData%\MarsCode\logs",
            r"%AppData%\Baidu\Wenxiaoyan\Cache",
            r"%AppData%\Baidu\Wenxiaoyan\logs",
            r"%LocalAppData%\DeepSeek\Cache",
            r"%LocalAppData%\DeepSeek\GPUCache",
            r"%LocalAppData%\DeepSeek\logs",
            r"%LocalAppData%\Qoder\Cache",
            r"%LocalAppData%\Qoder\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "Claude Code / Gemini / Codex / Agent 过程文件",
        name_en: "AI Agent Process Files (Claude / Gemini / Codex)",
        desc_zh: "AI 编程代理产生的调试日志、遥测、Shell 快照、粘贴缓存、文件历史与临时目录（不删对话与核心配置）。",
        desc_en: "AI coding agent debug logs, telemetry, shell snapshots, paste caches, file history, and temp dirs.",
        kind: AiCacheKind::AiTempFiles,
        raw_paths: &[
            r"%UserProfile%\.claude\debug",
            r"%UserProfile%\.claude\telemetry",
            r"%UserProfile%\.claude\shell-snapshots",
            r"%UserProfile%\.claude\paste-cache",
            r"%UserProfile%\.claude\file-history",
            r"%UserProfile%\.claude\statsig",
            r"%UserProfile%\.claude\todos",
            r"%UserProfile%\.gemini\tmp",
            r"%UserProfile%\.gemini\antigravity\logs",
            r"%UserProfile%\.gemini\antigravity\telemetry",
            r"%UserProfile%\.gemini\antigravity\cache",
            r"%UserProfile%\.gemini\antigravity\browser_recordings",
            r"%UserProfile%\.codex\log",
            r"%UserProfile%\.codex\logs",
            r"%UserProfile%\.codex\tmp",
            r"%UserProfile%\.codex\cache",
            r"%UserProfile%\.continue\logs",
            r"%UserProfile%\.continue\index\cache",
            r"%UserProfile%\.opencode\log",
            r"%UserProfile%\.opencode\logs",
            r"%UserProfile%\.opencode\cache",
            r"%UserProfile%\.iflow\logs",
            r"%UserProfile%\.iflow\tmp",
            r"%UserProfile%\.iflow\cache",
            r"%UserProfile%\.qwen\tmp",
            r"%UserProfile%\.qwen\logs",
            r"%UserProfile%\.qwen\cache",
            r"%UserProfile%\.easycode-user\logs",
            r"%UserProfile%\.easycode-user\cache",
            r"%UserProfile%\.easycode-user\tmp",
            r"%LocalAppData%\Temp\claude*",
            r"%LocalAppData%\Temp\codex*",
            r"%LocalAppData%\Temp\cursor*",
            r"%LocalAppData%\Temp\aider*",
            r"%LocalAppData%\Temp\gradio*",
            r"%LocalAppData%\Temp\comfyui*",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "AI 推理与多模态中间缓存 (Whisper / CLIP / ONNX / Matplotlib)",
        name_en: "AI Inference Intermediate Caches (Whisper / CLIP / ONNX)",
        desc_zh: "语音识别、视觉特征提取、ONNX 与绘图库的临时编译/中间缓存，可按需自动重建。",
        desc_en: "Intermediate caches for Whisper, CLIP, ONNX Runtime, and Matplotlib.",
        kind: AiCacheKind::AiModelsAndGpu,
        raw_paths: &[
            r"%UserProfile%\.cache\whisper",
            r"%UserProfile%\.cache\clip",
            r"%UserProfile%\.cache\open_clip",
            r"%UserProfile%\.cache\chroma",
            r"%UserProfile%\.cache\onnxruntime",
            r"%UserProfile%\.cache\transformers",
            r"%UserProfile%\.cache\matplotlib",
            r"%UserProfile%\.matplotlib",
            r"%LocalAppData%\Temp\matplotlib*",
        ],
        default_selected: true,
    },
    // --- AI Tools & Coding Assistants ---
    BuiltinAiTarget {
        name_zh: "Cursor 缓存与日志",
        name_en: "Cursor Cache & Logs",
        desc_zh: "Cursor 编辑器 Chromium 缓存、GPU 缓存与运行日志，不影响代码与设置。",
        desc_en: "Cursor IDE cache, GPU cache, and logs. Safe to remove.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\Cursor\Cache",
            r"%AppData%\Cursor\Code Cache",
            r"%AppData%\Cursor\GPUCache",
            r"%AppData%\Cursor\CachedData",
            r"%AppData%\Cursor\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "Windsurf 缓存与日志",
        name_en: "Windsurf Cache & Logs",
        desc_zh: "Windsurf AI 编辑器渲染缓存与日志文件。",
        desc_en: "Windsurf IDE cache and logs.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\Windsurf\Cache",
            r"%AppData%\Windsurf\Code Cache",
            r"%AppData%\Windsurf\GPUCache",
            r"%AppData%\Windsurf\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "Trae / Trae CN / Kiro 编辑器缓存",
        name_en: "Trae / Trae CN / Kiro IDE Cache",
        desc_zh: "字节 Trae（含国内版 Trae CN）与 Kiro AI 编程工具的缓存和日志目录。",
        desc_en: "Cache and logs for Trae, Trae CN, and Kiro AI IDEs.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\Trae\Cache",
            r"%AppData%\Trae\Code Cache",
            r"%AppData%\Trae\GPUCache",
            r"%AppData%\Trae\CachedData",
            r"%AppData%\Trae\logs",
            r"%AppData%\Trae CN\Cache",
            r"%AppData%\Trae CN\Code Cache",
            r"%AppData%\Trae CN\GPUCache",
            r"%AppData%\Trae CN\CachedData",
            r"%AppData%\Trae CN\logs",
            r"%AppData%\Kiro\Cache",
            r"%AppData%\Kiro\Code Cache",
            r"%AppData%\Kiro\GPUCache",
            r"%AppData%\Kiro\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "腾讯 WorkBuddy 缓存、日志与临时文件",
        name_en: "Tencent WorkBuddy Cache, Logs & Temp",
        desc_zh: "清理 WorkBuddy 在用户目录 (.workbuddy / WorkBuddy) 及 AppData 产生的缓存、日志、快照与临时文件，不影响账号配置。",
        desc_en: "WorkBuddy caches, logs, snapshots, and temp files in UserProfile and AppData.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%UserProfile%\.workbuddy\cache",
            r"%UserProfile%\.workbuddy\caches",
            r"%UserProfile%\.workbuddy\logs",
            r"%UserProfile%\.workbuddy\log",
            r"%UserProfile%\.workbuddy\tmp",
            r"%UserProfile%\.workbuddy\temp",
            r"%UserProfile%\.workbuddy\snapshots",
            r"%UserProfile%\.workbuddy\downloads",
            r"%UserProfile%\WorkBuddy\cache",
            r"%UserProfile%\WorkBuddy\logs",
            r"%UserProfile%\WorkBuddy\temp",
            r"%AppData%\WorkBuddy\Cache",
            r"%AppData%\WorkBuddy\Code Cache",
            r"%AppData%\WorkBuddy\GPUCache",
            r"%AppData%\WorkBuddy\DawnCache",
            r"%AppData%\WorkBuddy\DawnGraphiteCache",
            r"%AppData%\WorkBuddy\DawnWebGPUCache",
            r"%AppData%\WorkBuddy\CachedData",
            r"%AppData%\WorkBuddy\logs",
            r"%AppData%\WorkBuddy\Crashpad\reports",
            r"%AppData%\WorkBuddy\Service Worker\CacheStorage",
            r"%LocalAppData%\WorkBuddy\Cache",
            r"%LocalAppData%\WorkBuddy\Code Cache",
            r"%LocalAppData%\WorkBuddy\GPUCache",
            r"%LocalAppData%\WorkBuddy\logs",
            r"%LocalAppData%\WorkBuddy\EBWebView\Default\Cache",
            r"%LocalAppData%\Tencent\WorkBuddy\Cache",
            r"%LocalAppData%\Tencent\WorkBuddy\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "豆包 (Doubao) 桌面端缓存与日志",
        name_en: "Doubao Desktop Cache & Logs",
        desc_zh: "字节跳动豆包客户端的渲染缓存、GPU 缓存与运行日志，不影响对话与账号。",
        desc_en: "ByteDance Doubao desktop web/GPU cache and logs. Keeps chats and login.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\Doubao\Cache",
            r"%AppData%\Doubao\Code Cache",
            r"%AppData%\Doubao\GPUCache",
            r"%AppData%\Doubao\DawnCache",
            r"%AppData%\Doubao\logs",
            r"%LocalAppData%\Doubao\Cache",
            r"%LocalAppData%\Doubao\User Data\Default\Cache",
            r"%LocalAppData%\Doubao\User Data\Default\Code Cache",
            r"%LocalAppData%\Doubao\User Data\Default\GPUCache",
            r"%LocalAppData%\Doubao\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "腾讯元宝 (Yuanbao) 桌面端缓存与日志",
        name_en: "Tencent Yuanbao Cache & Logs",
        desc_zh: "腾讯元宝 AI 客户端的网页缓存、GPU 缓存与运行日志。",
        desc_en: "Tencent Yuanbao desktop cache and logs.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\Yuanbao\Cache",
            r"%AppData%\Yuanbao\Code Cache",
            r"%AppData%\Yuanbao\GPUCache",
            r"%AppData%\Yuanbao\logs",
            r"%AppData%\Tencent\Yuanbao\Cache",
            r"%AppData%\Tencent\Yuanbao\logs",
            r"%LocalAppData%\Tencent\Yuanbao\Cache",
            r"%LocalAppData%\Tencent\Yuanbao\GPUCache",
            r"%LocalAppData%\Tencent\Yuanbao\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "DeepSeek / Kimi / 智谱清言 / 通义千问客户端缓存",
        name_en: "DeepSeek / Kimi / ChatGLM / Qwen Cache",
        desc_zh: "国产主流大模型桌面客户端（DeepSeek、Kimi、智谱清言、通义千问、讯飞星火、纳米AI、文心一言）的缓存与日志。",
        desc_en: "Caches and logs for major Chinese LLM desktop apps (DeepSeek, Kimi, ChatGLM, Qwen, Spark, NanoAI, Wenxin).",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\DeepSeek\Cache",
            r"%AppData%\DeepSeek\Code Cache",
            r"%AppData%\DeepSeek\GPUCache",
            r"%AppData%\DeepSeek\logs",
            r"%AppData%\Kimi\Cache",
            r"%AppData%\Kimi\Code Cache",
            r"%AppData%\Kimi\GPUCache",
            r"%AppData%\Kimi\logs",
            r"%AppData%\ChatGLM\Cache",
            r"%AppData%\ChatGLM\GPUCache",
            r"%AppData%\ChatGLM\logs",
            r"%AppData%\Zhipu\Cache",
            r"%AppData%\Zhipu\logs",
            r"%AppData%\Tongyi\Cache",
            r"%AppData%\Tongyi\GPUCache",
            r"%AppData%\Tongyi\logs",
            r"%AppData%\Qwen\Cache",
            r"%AppData%\Qwen\GPUCache",
            r"%AppData%\Qwen\logs",
            r"%AppData%\iFlytek\SparkDesk\Cache",
            r"%AppData%\iFlytek\SparkDesk\logs",
            r"%AppData%\NanoAI\Cache",
            r"%AppData%\NanoAI\GPUCache",
            r"%AppData%\Baidu\Wenxin\Cache",
            r"%AppData%\Baidu\Wenxin\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "国产 AI 编程助手（通义灵码 / CodeBuddy / Qoder / Comate / CodeGeeX）",
        name_en: "Chinese AI Coding Tools (Lingma / CodeBuddy / Qoder / Comate / CodeGeeX)",
        desc_zh: "通义灵码、腾讯 CodeBuddy、阿里 Qoder、百度文心快码 Comate、智谱 CodeGeeX、华为 CodeArts 的本地缓存与日志。",
        desc_en: "Caches and logs for Lingma, CodeBuddy, Qoder, Comate, CodeGeeX, and CodeArts.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%UserProfile%\.lingma\logs",
            r"%UserProfile%\.lingma\cache",
            r"%AppData%\Qoder\Cache",
            r"%AppData%\Qoder\Code Cache",
            r"%AppData%\Qoder\GPUCache",
            r"%AppData%\Qoder\logs",
            r"%AppData%\CodeBuddy\Cache",
            r"%AppData%\CodeBuddy\Code Cache",
            r"%AppData%\CodeBuddy\GPUCache",
            r"%AppData%\CodeBuddy\logs",
            r"%UserProfile%\.comate\logs",
            r"%UserProfile%\.comate\cache",
            r"%UserProfile%\.codegeex\logs",
            r"%UserProfile%\.codegeex\cache",
            r"%AppData%\CodeArts\Cache",
            r"%AppData%\CodeArts\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "Claude Desktop / Cherry Studio / ChatBox / Jan / ComfyUI 缓存",
        name_en: "Claude / Cherry Studio / ChatBox / Jan / ComfyUI Cache",
        desc_zh: "桌面 AI 客户端的网页缓存、GPU 缓存与日志，不删除对话记录与 API 配置。",
        desc_en: "Web/GPU caches and logs for desktop AI clients. Keeps chat history and API keys.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\Claude\Cache",
            r"%AppData%\Claude\Code Cache",
            r"%AppData%\Claude\GPUCache",
            r"%AppData%\Claude\logs",
            r"%AppData%\CherryStudio\Cache",
            r"%AppData%\CherryStudio\Code Cache",
            r"%AppData%\CherryStudio\GPUCache",
            r"%AppData%\CherryStudio\logs",
            r"%AppData%\xyz.chatboxapp.app\Cache",
            r"%AppData%\xyz.chatboxapp.app\GPUCache",
            r"%AppData%\Jan\Cache",
            r"%AppData%\Jan\GPUCache",
            r"%AppData%\Jan\logs",
            r"%AppData%\ComfyUI\Cache",
            r"%AppData%\ComfyUI\GPUCache",
            r"%AppData%\ComfyUI\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "LM Studio / AnythingLLM 缓存与日志",
        name_en: "LM Studio / AnythingLLM Cache",
        desc_zh: "本地大模型客户端的界面缓存与日志，不删除已下载的模型权重。",
        desc_en: "UI caches and logs for local LLM apps. Keeps downloaded models.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\LM Studio\Cache",
            r"%AppData%\LM Studio\GPUCache",
            r"%AppData%\LM Studio\logs",
            r"%AppData%\anythingllm-desktop\Cache",
            r"%AppData%\anythingllm-desktop\GPUCache",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "Ollama 运行日志与未完成下载分片",
        name_en: "Ollama Logs & Partial Blobs",
        desc_zh: "清理 Ollama 运行日志及中断下载残留的 -partial 分片文件。",
        desc_en: "Ollama log files and incomplete -partial download blobs.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%LocalAppData%\Ollama\server*.log",
            r"%LocalAppData%\Ollama\app*.log",
            r"%UserProfile%\.ollama\models\blobs\*-partial",
        ],
        default_selected: true,
    },
    // --- AI Models, Inference & GPU Caches ---
    BuiltinAiTarget {
        name_zh: "PyTorch / TorchInductor / Triton 编译缓存",
        name_en: "PyTorch / TorchInductor / Triton Cache",
        desc_zh: "PyTorch JIT、Triton 内核编译缓存，下次推理时可自动重建。",
        desc_en: "Compiled kernel caches for PyTorch, TorchInductor, and Triton.",
        kind: AiCacheKind::AiModelsAndGpu,
        raw_paths: &[
            r"%UserProfile%\.triton\cache",
            r"%LocalAppData%\Temp\torchinductor_*",
            r"%UserProfile%\.cache\torch\inductor",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "NVIDIA CUDA / DirectML / Shader 推理缓存",
        name_en: "NVIDIA CUDA & Shader Cache",
        desc_zh: "GPU 计算与着色器编译缓存（CUDA ComputeCache / DXCache / GLCache）。",
        desc_en: "NVIDIA CUDA ComputeCache, DXCache, and GLCache.",
        kind: AiCacheKind::AiModelsAndGpu,
        raw_paths: &[
            r"%AppData%\NVIDIA\ComputeCache",
            r"%LocalAppData%\NVIDIA\DXCache",
            r"%LocalAppData%\NVIDIA\GLCache",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "VS Code / Antigravity / Zed 编辑器缓存",
        name_en: "VS Code / Antigravity / Zed Cache",
        desc_zh: "代码与 AI 编辑器的缓存、GPU 缓存与运行日志，不影响插件与配置。",
        desc_en: "IDE web/GPU caches and logs. Keeps extensions and settings.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[
            r"%AppData%\Code\Cache",
            r"%AppData%\Code\Code Cache",
            r"%AppData%\Code\GPUCache",
            r"%AppData%\Code\CachedData",
            r"%AppData%\Code\logs",
            r"%AppData%\Antigravity\Cache",
            r"%AppData%\Antigravity\Code Cache",
            r"%AppData%\Antigravity\GPUCache",
            r"%AppData%\Antigravity\logs",
            r"%LocalAppData%\Zed\logs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "JetBrains IDE 日志与旧版缓存",
        name_en: "JetBrains IDE Logs & Cache",
        desc_zh: "IntelliJ / PyCharm / RustRover / WebStorm 的运行日志。",
        desc_en: "Log directories for JetBrains IDEs.",
        kind: AiCacheKind::AiTools,
        raw_paths: &[r"%LocalAppData%\JetBrains\*\log"],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "HuggingFace / ModelScope 模型缓存（体积较大）",
        name_en: "HuggingFace & ModelScope Cache (Large)",
        desc_zh: "HuggingFace 与魔搭社区下载的模型与数据集缓存；删除后再次使用需重新下载，请按需勾选。",
        desc_en: "Downloaded HuggingFace & ModelScope models/datasets. Re-downloads when needed.",
        kind: AiCacheKind::AiModelsAndGpu,
        raw_paths: &[
            r"%UserProfile%\.cache\huggingface\hub",
            r"%UserProfile%\.cache\huggingface\datasets",
            r"%UserProfile%\.cache\huggingface\xet",
            r"%UserProfile%\.cache\modelscope\hub",
        ],
        default_selected: false,
    },
    BuiltinAiTarget {
        name_zh: "AMD / Intel GPU 着色器与推理缓存",
        name_en: "AMD & Intel GPU Shader Cache",
        desc_zh: "AMD DxCache / GLCache 与 Intel ShaderCache，下次运行自动重建。",
        desc_en: "AMD and Intel GPU shader/compute caches.",
        kind: AiCacheKind::AiModelsAndGpu,
        raw_paths: &[
            r"%LocalAppData%\AMD\DxCache",
            r"%LocalAppData%\AMD\GLCache",
            r"%LocalAppData%\Intel\ShaderCache",
        ],
        default_selected: true,
    },
    // --- Dev Package Managers ---
    BuiltinAiTarget {
        name_zh: "Python pip / uv / conda / poetry 缓存",
        name_en: "Python pip / uv / conda / poetry Cache",
        desc_zh: "Python 包管理器下载的 wheel 与压缩包缓存，不影响现有虚拟环境。",
        desc_en: "Cached wheels and packages for pip, uv, conda, and poetry.",
        kind: AiCacheKind::PackageManagers,
        raw_paths: &[
            r"%LocalAppData%\pip\cache",
            r"%LocalAppData%\uv\cache",
            r"%LocalAppData%\pypoetry\Cache",
            r"%UserProfile%\.conda\pkgs",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "Node.js npm / pnpm / yarn / bun 缓存",
        name_en: "Node.js npm / pnpm / yarn / bun Cache",
        desc_zh: "前端与 JS 运行时包管理器的下载缓存，不影响现有项目 node_modules。",
        desc_en: "Package caches for npm, pnpm, yarn, and bun.",
        kind: AiCacheKind::PackageManagers,
        raw_paths: &[
            r"%LocalAppData%\npm-cache",
            r"%AppData%\npm-cache",
            r"%LocalAppData%\pnpm\cache",
            r"%LocalAppData%\Yarn\Cache",
            r"%UserProfile%\.bun\install\cache",
        ],
        default_selected: true,
    },
    BuiltinAiTarget {
        name_zh: "Go / Cargo / Maven / Gradle / NuGet 依赖缓存",
        name_en: "Go / Cargo / Maven / Gradle / NuGet Cache",
        desc_zh: "Go、Cargo、Maven、Gradle 与 NuGet 本地依赖下载缓存。",
        desc_en: "Local package caches for Go, Cargo, Maven, Gradle, and NuGet.",
        kind: AiCacheKind::PackageManagers,
        raw_paths: &[
            r"%LocalAppData%\NuGet\v3-cache",
            r"%UserProfile%\.gradle\caches",
            r"%LocalAppData%\go-build",
            r"%UserProfile%\.cargo\registry",
        ],
        default_selected: false,
    },
];

/// Appends a note when some subdirectories were not measured due to the depth
/// cap, so the reported cache size is not silently undercounted.
fn with_truncation_note(desc_zh: String, desc_en: String, truncated: usize) -> (String, String) {
    if truncated == 0 {
        return (desc_zh, desc_en);
    }
    (
        format!("{}；{} 个深层子目录未计入", desc_zh, truncated),
        format!("{}; {} deep subdirectories not counted", desc_en, truncated),
    )
}

/// Scans built-in AI/dev caches AND optionally scans user project directories for build caches & AI temp files.
pub fn scan_ai_and_build_caches(
    project_roots: &[PathBuf],
    cancel: &AtomicBool,
) -> Vec<AiCacheItem> {
    let expander = PathExpander::new();
    let mut items: Vec<AiCacheItem> = BUILTIN_TARGETS
        .par_iter()
        .flat_map(|t| {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let mut found = Vec::new();
            for raw in t.raw_paths {
                for p in expander.resolve_paths(raw) {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if !p.exists() {
                        continue;
                    }
                    let (size, truncated) = path_size_cancellable(&p, cancel, 12);
                    if size == 0 {
                        continue;
                    }
                    let (desc_zh, desc_en) = with_truncation_note(
                        format!("{} ({})", t.desc_zh, p.to_string_lossy()),
                        format!("{} ({})", t.desc_en, p.to_string_lossy()),
                        truncated,
                    );
                    found.push(AiCacheItem {
                        id: format!("builtin:{}", p.to_string_lossy().to_ascii_lowercase()),
                        name_zh: t.name_zh.to_string(),
                        name_en: t.name_en.to_string(),
                        desc_zh,
                        desc_en,
                        kind: t.kind,
                        path: p,
                        size,
                        default_selected: t.default_selected,
                    });
                }
            }
            found
        })
        .collect();

    // Dynamically discover Chinese & global AI tool caches under %UserProfile%, %AppData%, %LocalAppData%
    if !cancel.load(Ordering::Relaxed) {
        let mut seen_paths: std::collections::HashSet<String> = items
            .iter()
            .map(|i| i.path.to_string_lossy().to_ascii_lowercase())
            .collect();
        scan_dynamic_user_ai_caches(cancel, &mut seen_paths, &mut items);
    }

    // Scan user-specified project roots for compilation caches and AI-generated temporary files
    for root in project_roots {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if root.is_dir() {
            scan_project_dir(root, 0, cancel, &mut items);
        }
    }

    items.sort_by(|a, b| b.size.cmp(&a.size));
    items
}

const DYNAMIC_AI_TOOL_KEYWORDS: &[(&str, &str)] = &[
    ("workbuddy", "WorkBuddy"),
    ("codebuddy", "CodeBuddy"),
    ("doubao", "豆包 (Doubao)"),
    ("yuanbao", "腾讯元宝 (Yuanbao)"),
    ("kimi", "Kimi"),
    ("deepseek", "DeepSeek"),
    ("qwen", "通义千问 (Qwen)"),
    ("tongyi", "通义 (Tongyi)"),
    ("lingma", "通义灵码 (Lingma)"),
    ("comate", "文心快码 (Comate)"),
    ("codegeex", "CodeGeeX"),
    ("marscode", "MarsCode"),
    ("trae", "Trae"),
    ("qoder", "Qoder"),
    ("cursor", "Cursor"),
    ("windsurf", "Windsurf"),
    ("codeium", "Codeium"),
    ("claude", "Claude"),
    ("gemini", "Gemini"),
    ("antigravity", "Antigravity"),
    ("codex", "Codex"),
    ("kiro", "Kiro"),
    ("cherrystudio", "Cherry Studio"),
    ("chatbox", "ChatBox"),
    ("ollama", "Ollama"),
    ("lm studio", "LM Studio"),
    ("anythingllm", "AnythingLLM"),
    ("comfyui", "ComfyUI"),
    ("dify", "Dify"),
    ("iflow", "iFlow"),
    ("opencode", "OpenCode"),
    ("cline", "Cline"),
    ("aider", "Aider"),
    ("continue", "Continue"),
    ("goose", "Goose"),
    ("augment", "Augment"),
    ("copilot", "Copilot"),
    ("tabnine", "Tabnine"),
    ("kilo", "Kilo Code"),
    ("easycode", "Easy Code"),
    ("sparkdesk", "讯飞星火"),
    ("wenxin", "文心一言"),
    ("chatglm", "智谱清言 (ChatGLM)"),
    ("zhipu", "智谱 AI"),
    ("nanoai", "纳米 AI"),
    ("coze", "扣子 (Coze)"),
    ("jimeng", "即梦 AI"),
    ("jianyingpro", "剪映 AI"),
    ("jianying", "剪映 AI"),
    ("ima", "腾讯 ima"),
    ("minimax", "MiniMax"),
    ("hailuo", "海螺 AI"),
    ("stepfun", "阶跃星辰"),
    ("yuewen", "跃问"),
    ("metaso", "秘塔 AI"),
    ("tiangong", "天工 AI"),
    ("sensechat", "商汤商量"),
    ("wanzhi", "万知 AI"),
    ("wenxiaoyan", "文小言"),
    ("baichuan", "百川智能"),
    ("codearts", "华为 CodeArts"),
    ("fastgpt", "FastGPT"),
    ("ragflow", "RAGFlow"),
    ("siliconflow", "硅基流动"),
    ("liblib", "LiblibAI"),
    ("xingtu", "醒图"),
    ("meitu", "美图 AI"),
];

const SAFE_AI_CACHE_SUBDIRS: &[&str] = &[
    "cache",
    "caches",
    "cache_data",
    "code cache",
    "gpucache",
    "dawncache",
    "dawngraphitecache",
    "dawnwebgpucache",
    "cacheddata",
    "cachedextensionvsixs",
    "cachedprofilesdata",
    "log",
    "logs",
    "tmp",
    "temp",
    "debug",
    "telemetry",
    "statsig",
    "todos",
    "crashpad",
    "crashdumps",
    "crashreports",
    "snapshots",
    "shell-snapshots",
    "paste-cache",
    "file-history",
    "browser_recordings",
    "scriptcache",
    "updater",
    "update-cache",
    "cachestorage",
];

fn match_ai_tool_label(dir_name_lower: &str) -> Option<&'static str> {
    let clean = dir_name_lower.trim_start_matches('.');
    for &(kw, label) in DYNAMIC_AI_TOOL_KEYWORDS {
        // Exact name match only. Substring and separator-prefix matching previously
        // mislabeled user folders (e.g. claude_notes, coze_projects) as AI tools and
        // auto-selected their cache subdirs; variant tool dirs are covered by the
        // builtin explicit-path targets.
        if clean == kw {
            return Some(label);
        }
    }
    None
}

fn scan_dynamic_user_ai_caches(
    cancel: &AtomicBool,
    seen_paths: &mut std::collections::HashSet<String>,
    out: &mut Vec<AiCacheItem>,
) {
    let mut base_roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        base_roots.push(home);
    }
    if let Some(roaming) = dirs::config_dir() {
        base_roots.push(roaming.join("Tencent"));
        base_roots.push(roaming);
    }
    if let Some(local) = dirs::data_local_dir() {
        base_roots.push(local.join("Tencent"));
        base_roots.push(local);
    }

    for base in base_roots {
        if cancel.load(Ordering::Relaxed) || !base.is_dir() {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&base) else {
            continue;
        };
        for entry in rd.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_dir() || ft.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            let Some(tool_label) = match_ai_tool_label(&lower) else {
                continue;
            };

            let tool_dir = entry.path();
            collect_ai_tool_cache_subdirs(&tool_dir, tool_label, 0, cancel, seen_paths, out);
        }
    }
}

fn collect_ai_tool_cache_subdirs(
    dir: &Path,
    tool_label: &str,
    depth: usize,
    cancel: &AtomicBool,
    seen_paths: &mut std::collections::HashSet<String>,
    out: &mut Vec<AiCacheItem>,
) {
    if cancel.load(Ordering::Relaxed) || depth > 2 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();

        if ft.is_dir() {
            if SAFE_AI_CACHE_SUBDIRS.contains(&name_lower.as_str()) {
                let key = path.to_string_lossy().to_ascii_lowercase();
                if seen_paths.insert(key.clone()) {
                    let (size, truncated) = path_size_cancellable(&path, cancel, 10);
                    if size > 0 {
                        let (desc_zh, desc_en) = with_truncation_note(
                            format!(
                                "自动识别的 {} 缓存/日志目录 ({})",
                                tool_label,
                                path.to_string_lossy()
                            ),
                            format!(
                                "Detected {} cache/log folder ({})",
                                tool_label,
                                path.to_string_lossy()
                            ),
                            truncated,
                        );
                        out.push(AiCacheItem {
                            id: format!("dyn_ai:{}", key),
                            name_zh: format!("{} 缓存与临时文件", tool_label),
                            name_en: format!("{} Cache & Temp", tool_label),
                            desc_zh,
                            desc_en,
                            kind: AiCacheKind::AiTools,
                            path,
                            size,
                            default_selected: true,
                        });
                    }
                }
            } else if matches!(
                name_lower.as_str(),
                "ebwebview" | "default" | "user data" | "service worker"
            ) {
                collect_ai_tool_cache_subdirs(
                    &path,
                    tool_label,
                    depth + 1,
                    cancel,
                    seen_paths,
                    out,
                );
            }
        } else if ft.is_file()
            && depth == 0
            && (name_lower.ends_with(".log") || name_lower.ends_with(".tmp"))
        {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if size >= 4096 {
                let key = path.to_string_lossy().to_ascii_lowercase();
                if seen_paths.insert(key.clone()) {
                    out.push(AiCacheItem {
                        id: format!("dyn_ai_file:{}", key),
                        name_zh: format!("{} 缓存与临时文件", tool_label),
                        name_en: format!("{} Cache & Temp", tool_label),
                        desc_zh: format!(
                            "{} 日志/临时文件 ({})",
                            tool_label,
                            path.to_string_lossy()
                        ),
                        desc_en: format!(
                            "{} log/temp file ({})",
                            tool_label,
                            path.to_string_lossy()
                        ),
                        kind: AiCacheKind::AiTools,
                        path,
                        size,
                        default_selected: true,
                    });
                }
            }
        }
    }
}

pub fn clean_ai_cache_items(items: &[AiCacheItem], mode: DeleteMode) -> DeleteSummary {
    let mut summary = DeleteSummary::default();

    for item in items {
        if !item.path.exists() {
            continue;
        }
        if item.path.is_file() {
            let sub = delete_paths(std::slice::from_ref(&item.path), mode);
            merge_summary(&mut summary, sub);
            continue;
        }

        // For directories: try whole-directory deletion first; if any file inside is locked
        // by a running app (e.g. Cursor/Chrome/Ollama), fall back to deleting individual
        // unlocked files inside the folder so we still reclaim as much space as possible.
        let sub = delete_paths(std::slice::from_ref(&item.path), mode);
        if sub.failed_count == 0 {
            merge_summary(&mut summary, sub);
        } else {
            let fallback = clean_directory_contents_best_effort(&item.path, mode);
            merge_summary(&mut summary, fallback);
        }
    }

    summary
}

fn merge_summary(dst: &mut DeleteSummary, src: DeleteSummary) {
    dst.deleted_count += src.deleted_count;
    dst.freed_bytes = dst.freed_bytes.saturating_add(src.freed_bytes);
    dst.failed_count += src.failed_count;
    dst.failed_paths.extend(src.failed_paths);
}

fn clean_directory_contents_best_effort(dir: &Path, mode: DeleteMode) -> DeleteSummary {
    let mut summary = DeleteSummary::default();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return summary;
    };

    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() && !p.is_symlink() {
            let sub = clean_directory_contents_best_effort(&p, mode);
            merge_summary(&mut summary, sub);
            let _ = std::fs::remove_dir(&p);
        } else if p.is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let res = match mode {
                DeleteMode::RecycleBin => trash::delete(&p).is_ok(),
                DeleteMode::Permanent => std::fs::remove_file(&p).is_ok(),
            };
            if res {
                summary.deleted_count += 1;
                summary.freed_bytes = summary.freed_bytes.saturating_add(size);
            } else {
                summary.failed_count += 1;
            }
        }
    }
    summary
}

fn scan_project_dir(dir: &Path, depth: usize, cancel: &AtomicBool, out: &mut Vec<AiCacheItem>) {
    if depth > 6 || cancel.load(Ordering::Relaxed) {
        return;
    }

    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in rd.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();

        if ft.is_dir() && !ft.is_symlink() {
            if lower == ".git" {
                continue;
            }

            // Detect known build / compilation cache directories
            if let Some((zh, en, default_sel)) = classify_build_cache_dir(&path, &lower) {
                let (size, truncated) = path_size_cancellable(&path, cancel, 12);
                if size > 0 {
                    let (desc_zh, desc_en) = with_truncation_note(
                        path.to_string_lossy().to_string(),
                        path.to_string_lossy().to_string(),
                        truncated,
                    );
                    out.push(AiCacheItem {
                        id: format!("build:{}", path.to_string_lossy().to_ascii_lowercase()),
                        name_zh: zh.to_string(),
                        name_en: en.to_string(),
                        desc_zh,
                        desc_en,
                        kind: AiCacheKind::BuildArtifacts,
                        path,
                        size,
                        default_selected: default_sel,
                    });
                }
                // Do not recurse inside already-matched build cache dirs
                continue;
            }

            // Check node_modules/.cache without deleting node_modules itself
            if lower == "node_modules" {
                let nm_cache = path.join(".cache");
                if nm_cache.is_dir() {
                    let (size, truncated) = path_size_cancellable(&nm_cache, cancel, 12);
                    if size > 0 {
                        let (desc_zh, desc_en) = with_truncation_note(
                            nm_cache.to_string_lossy().to_string(),
                            nm_cache.to_string_lossy().to_string(),
                            truncated,
                        );
                        out.push(AiCacheItem {
                            id: format!(
                                "build:{}",
                                nm_cache.to_string_lossy().to_ascii_lowercase()
                            ),
                            name_zh: "Node.js 模块编译缓存 (node_modules/.cache)".into(),
                            name_en: "Node.js Module Cache (node_modules/.cache)".into(),
                            desc_zh,
                            desc_en,
                            kind: AiCacheKind::BuildArtifacts,
                            path: nm_cache,
                            size,
                            default_selected: true,
                        });
                    }
                }
                continue;
            }

            scan_project_dir(&path, depth + 1, cancel, out);
        } else if ft.is_file() && is_ai_or_build_temp_file(&lower) {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if size > 0 {
                out.push(AiCacheItem {
                    id: format!("temp:{}", path.to_string_lossy().to_ascii_lowercase()),
                    name_zh: format!("临时文件：{}", name),
                    name_en: format!("Temp file: {}", name),
                    desc_zh: path.to_string_lossy().to_string(),
                    desc_en: path.to_string_lossy().to_string(),
                    kind: AiCacheKind::AiTempFiles,
                    path,
                    size,
                    default_selected: true,
                });
            }
        }
    }
}

fn classify_build_cache_dir(
    path: &Path,
    lower_name: &str,
) -> Option<(&'static str, &'static str, bool)> {
    let parent = path.parent();
    match lower_name {
        "__pycache__" => Some((
            "Python 字节码缓存 (__pycache__)",
            "Python Bytecode (__pycache__)",
            true,
        )),
        ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => Some((
            "Python 工具缓存 (pytest/mypy/ruff)",
            "Python Tool Cache",
            true,
        )),
        ".ipynb_checkpoints" => Some((
            "Jupyter 自动检查点 (.ipynb_checkpoints)",
            "Jupyter Checkpoints",
            true,
        )),
        ".turbo" | ".vite" | ".parcel-cache" | ".nuxt" | ".svelte-kit" => Some((
            "前端构建缓存 (.vite/.turbo/.nuxt)",
            "Frontend Build Cache",
            true,
        )),
        ".next" => {
            // Only flag .next if it's a Next.js cache dir
            Some((
                "Next.js 构建缓存 (.next)",
                "Next.js Build Cache (.next)",
                true,
            ))
        }
        "cmakefiles" => Some(("CMake 编译缓存 (CMakeFiles)", "CMake Build Cache", true)),
        "target" => {
            // Confirm it's a Rust or Maven project before flagging `target/`
            let is_rust_or_maven = parent
                .map(|p| p.join("Cargo.toml").exists() || p.join("pom.xml").exists())
                .unwrap_or(false);
            if is_rust_or_maven {
                Some((
                    "Rust/Maven 编译产物 (target)",
                    "Rust/Maven Build Target",
                    false,
                ))
            } else {
                None
            }
        }
        "obj" => {
            let is_dotnet = parent
                .and_then(|p| std::fs::read_dir(p).ok())
                .map(|rd| {
                    rd.flatten().any(|e| {
                        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                        n.ends_with(".csproj") || n.ends_with(".fsproj") || n.ends_with(".vbproj")
                    })
                })
                .unwrap_or(false);
            if is_dotnet {
                Some((
                    ".NET 中间编译目录 (obj)",
                    ".NET Intermediate Build (obj)",
                    true,
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn is_ai_or_build_temp_file(lower_name: &str) -> bool {
    lower_name.ends_with(".tmp")
        || lower_name.ends_with(".bak")
        || lower_name.ends_with(".orig")
        || lower_name.ends_with(".swp")
        || lower_name.ends_with(".pyc")
        || lower_name.ends_with(".pyo")
        || lower_name.starts_with("~$")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_temp_files() {
        assert!(is_ai_or_build_temp_file("draft.tmp"));
        assert!(is_ai_or_build_temp_file("main.rs.bak"));
        assert!(is_ai_or_build_temp_file("module.pyc"));
        assert!(is_ai_or_build_temp_file("~$report.docx"));
        assert!(!is_ai_or_build_temp_file("main.rs"));
    }

    #[test]
    fn ai_tool_label_requires_exact_name() {
        assert_eq!(match_ai_tool_label("claude"), Some("Claude"));
        assert_eq!(match_ai_tool_label("lm studio"), Some("LM Studio"));
        assert_eq!(match_ai_tool_label(".workbuddy"), Some("WorkBuddy"));
        // User folders that merely contain or start with a tool name must NOT match.
        assert_eq!(match_ai_tool_label("claude_notes"), None);
        assert_eq!(match_ai_tool_label("coze_projects"), None);
        assert_eq!(match_ai_tool_label("my_deepseek_logs"), None);
    }
}
