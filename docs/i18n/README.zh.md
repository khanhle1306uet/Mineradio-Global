<p align="center">
  <img src="../assets/banner.svg" alt="Mineradio Global Banner" width="100%" />
</p>

<h1 align="center">Mineradio Global</h1>

<p align="center">
  <strong>沉浸式 3D Windows 桌面音乐与全球视觉电台播放器 • 6 种语言 • 8+ 音乐平台</strong>
</p>

<p align="center">
  <a href="../../README.md">English</a> |
  <a href="README.vi.md">Tiếng Việt</a> |
  <a href="README.ja.md">日本語</a> |
  <a href="README.ko.md">한국어</a> |
  <strong>中文</strong> |
  <a href="README.es.md">Español</a>
</p>

<p align="center">
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/releases/latest">
    <img src="https://img.shields.io/badge/Release-v3.0.0-06b6d4?style=for-the-badge&logo=github" alt="Release v3.0.0" />
  </a>
  <a href="../../LICENSE">
    <img src="https://img.shields.io/badge/License-GPL--3.0-8b5cf6?style=for-the-badge" alt="License GPL-3.0" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-0ea5e9?style=for-the-badge&logo=windows" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Languages-6%20Locales-ec4899?style=for-the-badge" alt="6 Languages" />
  <img src="https://img.shields.io/badge/Providers-8%2B%20Global%20%26%20FM-10b981?style=for-the-badge" alt="8+ Providers" />
</p>

<p align="center">
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/stargazers">
    <img src="https://img.shields.io/github/stars/khanhle1306uet/Mineradio-Global?style=social" alt="GitHub Stars" />
  </a>
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/network/members">
    <img src="https://img.shields.io/github/forks/khanhle1306uet/Mineradio-Global?style=social" alt="GitHub Forks" />
  </a>
  <a href="https://github.com/khanhle1306uet/Mineradio-Global/issues">
    <img src="https://img.shields.io/github/issues/khanhle1306uet/Mineradio-Global?style=flat-square&color=f43f5e" alt="GitHub Issues" />
  </a>
</p>

---

**Mineradio Global** 将你的 Windows 桌面打造成实时 3D 视听音乐空间。基于 Electron、Three.js 与 WebAudio 构建，集成**免登录全球音乐流媒体**、**30,000+ 全球实时 FM/网络电台**、**节拍同步 3D 粒子舞台**、**3D 悬浮与桌面歌词**、**Wallpaper Engine DWM 桌面模式**以及**最高 120 FPS 的智能 GPU 分级调度**，并支持 **6 种语言无损实时切换**。

---

## 视觉展示

| 主页仪表盘 (Home Dashboard) | 3D 粒子舞台与悬浮歌词 |
| :---: | :---: |
| ![Mineradio Global Home Dashboard](../assets/screenshots/home-en.png) | ![3D Particle Stage and Floating Lyrics](../assets/screenshots/stage-3d-lyrics.png) |
| **全球实时电台与发现** | **实时视觉控制台 (Visual FX Console)** |
| ![Global Radio Browser and Providers](../assets/screenshots/global-radio.png) | ![Visual FX Console](../assets/screenshots/fx-console.png) |

<p align="center">
  <img src="../assets/readme/cinema-beat-smoke.png" alt="Beat-Synced Cinema Camera Stage" width="92%" />
  <br />
  <sub><em>节拍同步电影镜头与烟雾粒子舞台</em></sub>
</p>

---

## 核心特性

- **免登录 8+ 全球音乐平台与 30,000+ 实时电台**
  无需强制登录即可畅听：**YouTube Music**、**SoundCloud**、**Audius**、**Deezer**、**JioSaavn**、**NhacCuaTui**、**LRCLIB**（动态歌词）与 **Radio Browser**（覆盖全球 30,000+ 按国家与流派分类的 FM/网络电台），同时支持可选 **Spotify** 接入与 **本地 FLAC/MP3/WAV** 曲库。
- **实时 3D 粒子舞台与视觉预设**
  基于 Three.js 的 GPU 加速粒子场（`emily`、安魂、星河、唱片、星球、滚筒、虚空），随频谱能量、BPM 节拍图和专辑封面深度实时律动。
- **3D 悬浮歌词、桌面歌词与节拍电影镜头**
  支持分帧纹理上传的清晰 3D 舞台歌词、可锁定鼠标穿透的半透明桌面歌词悬浮窗，以及随节奏推进的电影镜头运镜。
- **Wallpaper Engine 与完整 Windows 桌面模式**
  原生 Windows `WorkerW` DWM 桌面层集成，让 Mineradio 直接运行在桌面图标之后成为可交互的实时音乐壁纸，并支持索引本地 Wallpaper Engine 视频与场景库。
- **Visual FX 控制台与 3D 歌单架**
  自由调节粒子密度、辉光强度、镜头震动、配色方案、玻璃色差及 4 个自定义视觉存档槽位，并支持右键呼出旋转 3D 歌单架。
- **6 种语言实时切换（`EN` / `VI` / `JA` / `KO` / `ZH` / `ES`）**
  自动识别系统语言，可在不中断播放的情况下于英语、越南语、日语、韩语、中文和西班牙语之间无损切换。
- **智能 GPU 分级 + Ultra-Lite 2D 极简模式**
  兼顾轻薄本核显与高刷独显设备：在空闲或隐藏时消除多余模糊开销，同时在激活状态下保留 100% 原版磨砂玻璃质感。

---

## 实测性能基准

测试环境：**Intel Core i5-1334U / Intel UHD Graphics（集成核显，Windows 11 x64）**：

| 场景 | 优化前 | Mineradio Global v3.0.0 | 提升幅度与说明 |
| --- | :---: | :---: | --- |
| **主页待机 (Home Idle)** | `34.9 FPS` | **`120.3 FPS`** | **+244.7%** — 空闲时消除 `-100%` 隐藏模糊开销 |
| **3D 舞台 + 歌词播放** | `18.9 FPS` | **`49.8 FPS`** | **+163.5%** — 完整保留 100% 原版磨砂玻璃与粒子特效 |
| **Ultra-Lite 2D 模式** | — | **`120.4 FPS`** | 零 WebGL 2D 降级模式，极致省电与低占用 |

---

## 快速开始

### 方式 1 — Windows 一键安装包（推荐）

1. 前往 [GitHub Releases](https://github.com/khanhle1306uet/Mineradio-Global/releases/latest) 下载 **`Mineradio-Global-3.0.0-Setup.exe`**。
2. 如需校验完整性，可核对发布页提供的 `SHA256SUMS.txt`。
3. 运行安装程序（默认优先安装至非 `C:` 盘的独立 `Mineradio` 文件夹，无其他盘符时回退至 `C:\Mineradio`），安装完成后即可启动 **Mineradio Global**。

> [!NOTE]
> 未签名的独立开源 Electron 安装包首次运行可能会触发 Windows SmartScreen 提示。请务必仅从官方 `khanhle1306uet/Mineradio-Global` Releases 页面下载。

### 方式 2 — 从源码运行与打包

**环境要求：** [Node.js](https://nodejs.org/) `20+`（基于 Node `24.x` 开发验证），Windows 10/11 x64。

```bash
git clone https://github.com/khanhle1306uet/Mineradio-Global.git
cd Mineradio-Global
npm install
npm start
```

构建 Windows NSIS 安装包（输出至 `dist/Mineradio-Global-3.0.0-Setup.exe`）：

```bash
npm run build:win
```

运行静态检查与单元测试：

```bash
node scripts/quick-check.js
```

---

## 系统架构

```mermaid
flowchart LR
  subgraph Electron["Electron 桌面宿主 (desktop/main.js)"]
    DWM["Windows WorkerW / DWM 桌面模式"]
    IPC["可信 IPC 通信桥与窗口生命周期"]
    LYR["半透明桌面歌词窗口"]
  end

  subgraph Backend["本地 Node.js 服务引擎 (server.js)"]
    REG["统一音源注册中心"]
    SSRF["SSRF DNS 重绑定防护与 HLS 回环代理"]
    YTDLP["yt-dlp SHA-256 校验解析器"]
    DJ["BPM / 节拍分析器"]
  end

  subgraph Providers["全球音乐与电台数据源"]
    P1["YT Music / SoundCloud / Audius"]
    P2["Deezer / JioSaavn / NhacCuaTui"]
    P3["Radio Browser (30,000+ FM) / LRCLIB"]
    P4["Spotify (可选) 与本地 FLAC"]
  end

  subgraph Renderer["渲染端 UI 与 3D 舞台 (public/)"]
    THREE["Three.js 3D 粒子与电影镜头"]
    FX["Visual FX 控制台与 3D 歌单架"]
    I18N["6 语言实时 i18n 引擎"]
    PERF["智能 GPU 分级与 Ultra-Lite 2D"]
  end

  Electron <-->|contextIsolation IPC| Renderer
  Renderer <-->|127.0.0.1 HTTP + Audio Stream| Backend
  REG --> Providers
  SSRF --> Providers
  YTDLP --> P1
```

---

## 安全加固

Mineradio Global v3.0.0 在网络代理、外部二进制调用和 Electron IPC 层实施了纵深防御：

- **SSRF DNS 重绑定防护与 HLS 回环代理**：所有外发音频/HLS 代理路由在发起连接前都会校验 URL 并执行 DNS 解析（`dns.lookup(..., { all: true })`），拦截回环地址、链路本地地址、RFC 1918 内网地址及组播 IP。
- **Fail-Closed `yt-dlp` SHA-256 校验**：按需下载的 `yt-dlp` 可执行文件在运行前必须通过官方 `SHA2-256SUMS` 哈希与文件魔数校验，不匹配即刻中止。
- **DOM XSS 防护与 IPC 信任边界**：渲染窗口启用 `contextIsolation: true` 与严格的 IPC 发送方校验，可选的个人 Token/Cookie 仅保存在本地目录。

详情请参阅 [SECURITY.md](../../SECURITY.md) 与 [PRIVACY.md](../../PRIVACY.md)。

---

## Star History

<p align="center">
  <a href="https://star-history.com/#khanhle1306uet/Mineradio-Global&Date">
    <img src="https://api.star-history.com/svg?repos=khanhle1306uet/Mineradio-Global&type=Date" alt="Star History Chart" width="85%" />
  </a>
</p>

---

## 参与贡献

欢迎提交代码改进、问题反馈、多语言翻译或新的免登录音乐/电台数据源！

- 请阅读 [CONTRIBUTING.md](../../CONTRIBUTING.md) 了解开发环境配置与测试规范。
- 参与社区交流请遵守 [CODE_OF_CONDUCT.md](../../CODE_OF_CONDUCT.md)。
- 可通过 [缺陷反馈](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=bug_report.yml)、[功能建议](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=feature_request.yml) 或 [音源接入请求](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=provider_request.yml) 提交 Issue。

---

## 上游致谢与版权声明

**Mineradio Global** 由 **Khanh Le ([@khanhle1306uet](https://github.com/khanhle1306uet))** 维护，基于 **XxHuberrr** 原创的 **[Mineradio](https://github.com/XxHuberrr/Mineradio-paused)** 衍生发展，保留并致敬原作者打造的界面视觉方向、MR Logo、3D 粒子舞台与电影镜头系统。

同时感谢 **emily**（早期视觉底层想法与 `emily` 预设共创者）、上游开源贡献者（**SLYysl/cuefield-mineradio**、**ww085213/Mineradio-LX-Music**、**Wx2yZx/Mineradio-Qishui-QR-Login**）及早期测试伙伴。完整第三方声明见 [NOTICE.md](../../NOTICE.md) 与 [docs/THIRD_PARTY_PORTS.md](../THIRD_PARTY_PORTS.md)。

---

## 开源许可

本项目采用 **GNU General Public License v3.0 (`GPL-3.0-only`)** 协议开源，完整条款见 [LICENSE](../../LICENSE)。

> Mineradio Global 为独立开源客户端，不隶属于 YouTube Music、SoundCloud、Audius、Deezer、JioSaavn、NhacCuaTui、Spotify 或任何广播电台机构。用户需自行遵守各第三方平台的服务条款与版权规范。
