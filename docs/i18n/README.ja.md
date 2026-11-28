<p align="center">
  <img src="../assets/banner.svg" alt="Mineradio Global Banner" width="100%" />
</p>

<h1 align="center">Mineradio Global</h1>

<p align="center">
  <strong>没入型 3D Windows ミュージック＆グローバル・ビジュアルラジオプレイヤー • 6言語対応 • 8+ プラットフォーム</strong>
</p>

<p align="center">
  <a href="../../README.md">English</a> |
  <a href="README.vi.md">Tiếng Việt</a> |
  <strong>日本語</strong> |
  <a href="README.ko.md">한국어</a> |
  <a href="README.zh.md">中文</a> |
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

**Mineradio Global** は、Windows デスクトップをリアルタイムの 3D オーディオ・ビジュアルステージへと変える次世代音楽プレイヤーです。Electron、Three.js、WebAudio を基盤に、**ログイン不要のグローバル音楽ストリーミング**、**30,000以上の世界中のライブ FM / ネットラジオ**、**ビート同期 3D パーティクルステージ**、**3D フローティング＆デスクトップ歌詞**、**Wallpaper Engine DWM デスクトップモード**、そして **最大 120 FPS のスマート GPU ティアリング**を統合し、**6言語のリアルタイム切り替え**に対応しています。

---

## ビジュアルショーケース

| ホームダッシュボード (Home Dashboard) | 3D パーティクルステージ＆フローティング歌詞 |
| :---: | :---: |
| ![Mineradio Global Home Dashboard](../assets/screenshots/home-en.png) | ![3D Particle Stage and Floating Lyrics](../assets/screenshots/stage-3d-lyrics.png) |
| **グローバル・ライブラジオ＆ディスカバリー** | **リアルタイム Visual FX コンソール** |
| ![Global Radio Browser and Providers](../assets/screenshots/global-radio.png) | ![Visual FX Console](../assets/screenshots/fx-console.png) |

<p align="center">
  <img src="../assets/readme/cinema-beat-smoke.png" alt="Beat-Synced Cinema Camera Stage" width="92%" />
  <br />
  <sub><em>ビート同期シネマカメラ＆スモークパーティクルステージ</em></sub>
</p>

---

## 主な特徴

- **ログイン不要の 8+ 音楽プロバイダー＆ 30,000+ ライブ FM ラジオ**
  アカウント登録なしで即座に再生：**YouTube Music**、**SoundCloud**、**Audius**、**Deezer**、**JioSaavn**、**NhacCuaTui**、**LRCLIB**（同期歌詞）、**Radio Browser**（国・ジャンル別 30,000 局以上のライブ FM/インターネットラジオ）。さらにオプションの **Spotify** 連携や **ローカル FLAC/MP3/WAV** ライブラリにも対応。
- **リアルタイム 3D パーティクルステージ＆プリセット**
  GPU アクセラレーションによる Three.js パーティクル（`emily`、Requiem、Galaxy、Vinyl、Planet、Cylinder、Void）が、周波数エネルギー、BPM ビートマップ、アルバムジャケットの深度に応じて動的に反応します。
- **3D フローティング歌詞・デスクトップ歌詞＆ビート同期シネマカメラ**
  フレーム予算制御テクスチャアップロードによる鮮明な 3D ステージ歌詞、クリック透過ロック付きの半透明デスクトップ歌詞オーバーレイ、リズムに連動するシネマカメラを搭載。
- **Wallpaper Engine 連携＆ Windows フルデスクトップモード**
  Windows ネイティブの `WorkerW` DWM レイヤー統合により、デスクトップアイコンの背面でライブ音楽壁紙として動作。ローカルの Wallpaper Engine 動画/シーンのインデックス表示にも対応。
- **Visual FX コンソール＆ 3D プレイリストシェルフ**
  パーティクル密度、ブルーム発光、カメラ振動、カラーパレット、グラスの質感、4つのカスタム保存スロットを自在に調整可能。右クリックで回転する 3D プレイリストシェルフも呼び出せます。
- **6言語ライブ切り替え (`EN` / `VI` / `JA` / `KO` / `ZH` / `ES`)**
  OS の言語設定を自動判定し、再生を止めることなく英語・ベトナム語・日本語・韓国語・中国語・スペイン語をロスレスで即座に切り替えられます。
- **スマート GPU ティアリング ＋ Ultra-Lite 2D モード**
  内蔵 GPU 搭載ノート PC から高リフレッシュレート環境まで最適化。待機中の不要なブラー負荷を排除しつつ、アクティブ時はオリジナルすりガラス表現を 100% 維持します。

---

## 実測パフォーマンスベンチマーク

**Intel Core i5-1334U / Intel UHD Graphics（内蔵 GPU・Windows 11 x64）** での実測値：

| シナリオ | 最適化前 | Mineradio Global v3.0.0 | 改善率・備考 |
| --- | :---: | :---: | --- |
| **ホーム待機時 (Home Idle)** | `34.9 FPS` | **`120.3 FPS`** | **+244.7%** — 非表示時の不要なブラー処理を `-100%` 削減 |
| **3D ステージ＋歌詞再生中** | `18.9 FPS` | **`49.8 FPS`** | **+163.5%** — すりガラス＆パーティクル演出を 100% 維持 |
| **Ultra-Lite 2D モード** | — | **`120.4 FPS`** | WebGL を使わない超軽量 2D フォールバック（省電力・低負荷） |

---

## クイックスタート

### 方法 1 — Windows ワンクリックインストーラー（推奨）

1. [GitHub Releases](https://github.com/khanhle1306uet/Mineradio-Global/releases/latest) から **`Mineradio-Global-3.0.0-Setup.exe`** をダウンロードします。
2. 必要に応じて、リリースの `SHA256SUMS.txt` とハッシュ値を照合してください。
3. インストーラーを実行して（利用可能な場合は `C:` 以外のドライブの専用 `Mineradio` フォルダ、または `C:\Mineradio` に安全にインストールされます）、**Mineradio Global** を起動します。

> [!NOTE]
> 未署名のインディー Electron インストーラーは、初回起動時に Windows SmartScreen の確認画面が表示される場合があります。必ず公式の `khanhle1306uet/Mineradio-Global` リリースページからダウンロードしてください。

### 方法 2 — ソースコードから起動・ビルド

**動作要件:** [Node.js](https://nodejs.org/) `20+`（Node `24.x` で開発・検証済み）、Windows 10/11 x64。

```bash
git clone https://github.com/khanhle1306uet/Mineradio-Global.git
cd Mineradio-Global
npm install
npm start
```

Windows NSIS インストーラー（`dist/Mineradio-Global-3.0.0-Setup.exe`）のビルド：

```bash
npm run build:win
```

静的チェックおよびユニットテストの実行：

```bash
node scripts/quick-check.js
```

---

## アーキテクチャ

```mermaid
flowchart LR
  subgraph Electron["Electron デスクトップホスト (desktop/main.js)"]
    DWM["Windows WorkerW / DWM デスクトップモード"]
    IPC["信頼済み IPC ブリッジ＆ウィンドウ制御"]
    LYR["半透明デスクトップ歌詞ウィンドウ"]
  end

  subgraph Backend["ローカル Node.js エンジン (server.js)"]
    REG["統合プロバイダーレジストリ"]
    SSRF["SSRF DNS リバインディング対策＆ HLS ループバックプロキシ"]
    YTDLP["SHA-256 検証付き yt-dlp リゾルバ"]
    DJ["BPM / ビートマップ解析エンジン"]
  end

  subgraph Providers["グローバル音楽＆ラジオプロバイダー"]
    P1["YT Music / SoundCloud / Audius"]
    P2["Deezer / JioSaavn / NhacCuaTui"]
    P3["Radio Browser (30,000+ FM) / LRCLIB"]
    P4["Spotify (任意) ＆ ローカル FLAC"]
  end

  subgraph Renderer["レンダラー UI ＆ 3D ステージ (public/)"]
    THREE["Three.js 3D パーティクル＆シネマカメラ"]
    FX["Visual FX コンソール＆ 3D シェルフ"]
    I18N["6言語ライブ i18n エンジン"]
    PERF["スマート GPU ティアリング＆ Ultra-Lite 2D"]
  end

  Electron <-->|contextIsolation IPC| Renderer
  Renderer <-->|127.0.0.1 HTTP + Audio Stream| Backend
  REG --> Providers
  SSRF --> Providers
  YTDLP --> P1
```

---

## セキュリティ強化

Mineradio Global v3.0.0 は、ネットワークプロキシ、外部バイナリ、Electron IPC に対して多層防御を実装しています：

- **SSRF DNS リバインディング対策＆ HLS ループバックプロキシ**：音声・HLS プロキシルートは接続前に URL 検証と DNS 解決（`dns.lookup(..., { all: true })`）を行い、ループバック・リンクローカル・RFC 1918 プライベート IP・マルチキャストアドレスを遮断します。
- **Fail-Closed 方式の `yt-dlp` SHA-256 検証**：オンデマンドでダウンロードされる `yt-dlp` バイナリは、実行前に公式 `SHA2-256SUMS` および実行ファイルマジックバイトを検証し、不一致時は即座に中止します。
- **DOM XSS 対策＆ IPC 信頼境界**：ブラウザウィンドウで `contextIsolation: true` と厳格な IPC 送信元検証を強制し、任意のトークン・Cookie はローカル環境のみに保持されます。

詳細は [SECURITY.md](../../SECURITY.md) および [PRIVACY.md](../../PRIVACY.md) をご覧ください。

---

## Star History

<p align="center">
  <a href="https://star-history.com/#khanhle1306uet/Mineradio-Global&Date">
    <img src="https://api.star-history.com/svg?repos=khanhle1306uet/Mineradio-Global&type=Date" alt="Star History Chart" width="85%" />
  </a>
</p>

---

## コントリビューション

バグ報告、機能提案、翻訳の改善、新しいログイン不要プロバイダーの追加など、あらゆるコントリビューションを歓迎します！

- 開発環境のセットアップやテスト手順は [CONTRIBUTING.md](../../CONTRIBUTING.md) をご確認ください。
- 参加前に [CODE_OF_CONDUCT.md](../../CODE_OF_CONDUCT.md) をお読みください。
- [バグ報告](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=bug_report.yml)、[機能リクエスト](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=feature_request.yml)、または [プロバイダー追加リクエスト](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=provider_request.yml) から Issue を作成できます。

---

## クレジット＆アップストリーム帰属

**Mineradio Global** は **Khanh Le ([@khanhle1306uet](https://github.com/khanhle1306uet))** によってメンテナンスされており、オリジナルの **[Mineradio](https://github.com/XxHuberrr/Mineradio-paused)**（作者：**XxHuberrr**）の優れたビジュアル設計、MR ロゴ、3D パーティクルステージ、シネマカメラ構想を基盤としています。

初期ビジュアル方向性および `emily` プリセットの共同制作者である **emily** 氏、ならびにコミュニティコントリビューター（**SLYysl/cuefield-mineradio**、**ww085213/Mineradio-LX-Music**、**Wx2yZx/Mineradio-Qishui-QR-Login**）と初期テスターの皆様に深く感謝申し上げます。サードパーティ帰属の詳細は [NOTICE.md](../../NOTICE.md) および [docs/THIRD_PARTY_PORTS.md](../THIRD_PARTY_PORTS.md) に記載しています。

---

## ライセンス

**GNU General Public License v3.0 (`GPL-3.0-only`)** の下で公開されています。全文は [LICENSE](../../LICENSE) をご参照ください。

> Mineradio Global は独立したオープンソースクライアントであり、YouTube Music、SoundCloud、Audius、Deezer、JioSaavn、NhacCuaTui、Spotify、または各ラジオ放送局とは提携していません。各サービスの利用規約および著作権ルールの遵守は利用者の責任となります。
