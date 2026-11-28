<p align="center">
  <img src="../assets/banner.svg" alt="Mineradio Global Banner" width="100%" />
</p>

<h1 align="center">Mineradio Global</h1>

<p align="center">
  <strong>몰입형 3D Windows 뮤직 &amp; 글로벌 비주얼 라디오 플레이어 • 6개 언어 • 8+ 플랫폼</strong>
</p>

<p align="center">
  <a href="../../README.md">English</a> |
  <a href="README.vi.md">Tiếng Việt</a> |
  <a href="README.ja.md">日本語</a> |
  <strong>한국어</strong> |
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

**Mineradio Global**은 Windows 데스크톱을 실시간 3D 오디오-비주얼 무대로 바꾸는 차세대 음악 플레이어입니다. Electron, Three.js, WebAudio 기반으로 제작되어 **로그인 없는 글로벌 음악 스트리밍**, **전 세계 30,000개 이상의 실시간 FM/인터넷 라디오**, **비트 동기화 3D 파티클 스테이지**, **3D 플로팅 및 데스크톱 가사**, **Wallpaper Engine DWM 데스크톱 모드**, 그리고 **최대 120 FPS의 스마트 GPU 티어링**을 제공하며 **6개 언어 실시간 전환**을 지원합니다.

---

## 비주얼 쇼케이스

| 홈 대시보드 (Home Dashboard) | 3D 파티클 스테이지 &amp; 플로팅 가사 |
| :---: | :---: |
| ![Mineradio Global Home Dashboard](../assets/screenshots/home-en.png) | ![3D Particle Stage and Floating Lyrics](../assets/screenshots/stage-3d-lyrics.png) |
| **글로벌 라이브 라디오 &amp; 탐색** | **실시간 Visual FX 콘솔** |
| ![Global Radio Browser and Providers](../assets/screenshots/global-radio.png) | ![Visual FX Console](../assets/screenshots/fx-console.png) |

<p align="center">
  <img src="../assets/readme/cinema-beat-smoke.png" alt="Beat-Synced Cinema Camera Stage" width="92%" />
  <br />
  <sub><em>비트 동기화 시네마 카메라 &amp; 스모크 파티클 스테이지</em></sub>
</p>

---

## 주요 기능

- **로그인 없는 8+ 글로벌 음악 &amp; 30,000+ 라이브 FM 라디오**
  필수 로그인 없이 즉시 감상: **YouTube Music**, **SoundCloud**, **Audius**, **Deezer**, **JioSaavn**, **NhacCuaTui**, **LRCLIB**(싱크 가사), **Radio Browser**(국가·장르별 30,000+ 전 세계 FM/인터넷 라디오). 선택형 **Spotify** 연동 및 **로컬 FLAC/MP3/WAV** 라이브러리도 지원합니다.
- **실시간 3D 파티클 스테이지 &amp; 프리셋**
  GPU 가속 Three.js 파티클 필드(`emily`, Requiem, Galaxy, Vinyl, Planet, Cylinder, Void)가 실시간 주파수 에너지, BPM 비트맵, 앨범 아트 깊이에 맞춰 역동적으로 반응합니다.
- **3D 플로팅 &amp; 데스크톱 가사 + 비트 동기화 시네마 카메라**
  프레임 예산 기반 텍스처 업로드를 적용한 선명한 3D 스테이지 가사, 클릭 투과 잠금을 지원하는 반투명 데스크톱 가사 오버레이, 리듬감 있는 시네마 카메라 모션을 제공합니다.
- **Wallpaper Engine &amp; Windows 풀 데스크톱 모드**
  Windows 네이티브 `WorkerW` DWM 통합으로 바탕화면 아이콘 뒤에서 인터랙티브 음악 배경화면처럼 동작하며, 로컬 Wallpaper Engine 영상/씬 라이브러리 인덱싱도 지원합니다.
- **Visual FX 콘솔 &amp; 3D 플레이리스트 셸프**
  파티클 밀도, 글로우, 카메라 흔들림, 색상 팔레트, 유리 질감 색수차, 4개의 사용자 저장 슬롯을 세밀하게 조절할 수 있으며, 우클릭으로 3D 회전 플레이리스트 셸프를 호출할 수 있습니다.
- **6개 언어 실시간 전환 (`EN` / `VI` / `JA` / `KO` / `ZH` / `ES`)**
  OS 언어를 자동 감지하며 음악 재생 중단 없이 영어, 베트남어, 일본어, 한국어, 중국어, 스페인어 간 손실 없는 즉시 전환을 지원합니다.
- **스마트 GPU 티어링 + Ultra-Lite 2D 모드**
  내장 그래픽 노트북부터 고주사율 시스템까지 최적화되어 유휴 상태의 숨겨진 블러 오버헤드를 제거하면서도 활성 시 원본 프로스트 글래스 효과를 100% 유지합니다.

---

## 검증된 성능 벤치마크

**Intel Core i5-1334U / Intel UHD Graphics(내장 GPU, Windows 11 x64)** 환경 실측 기준:

| 시나리오 | 최적화 전 | Mineradio Global v3.0.0 | 향상률 및 참고 |
| --- | :---: | :---: | --- |
| **홈 유휴 상태 (Home Idle)** | `34.9 FPS` | **`120.3 FPS`** | **+244.7%** — 비활성 숨겨진 블러 `-100%` 제거 |
| **3D + 가사 활성 재생** | `18.9 FPS` | **`49.8 FPS`** | **+163.5%** — 원본 프로스트 글래스 &amp; 3D 효과 100% 유지 |
| **Ultra-Lite 2D 모드** | — | **`120.4 FPS`** | 초저전력·저부하를 위한 WebGL 없는 2D 폴백 모드 |

---

## 빠른 시작

### 방법 1 — Windows 원클릭 설치 파일 (권장)

1. [GitHub Releases](https://github.com/khanhle1306uet/Mineradio-Global/releases/latest)에서 **`Mineradio-Global-3.0.0-Setup.exe`**를 다운로드합니다.
2. 필요 시 릴리스의 `SHA256SUMS.txt`로 파일 무결성을 검증하세요.
3. 설치 프로그램을 실행하면(`C:` 이외의 드라이브가 있을 경우 해당 드라이브의 전용 `Mineradio` 폴더에 우선 설치, 없으면 `C:\Mineradio`) **Mineradio Global**을 바로 실행할 수 있습니다.

> [!NOTE]
> 코드 서명이 없는 인디 Electron 설치 프로그램은 첫 실행 시 Windows SmartScreen 경고가 표시될 수 있습니다. 반드시 공식 `khanhle1306uet/Mineradio-Global` GitHub Releases 페이지에서만 다운로드하세요.

### 방법 2 — 소스 코드에서 실행 및 빌드

**사전 요구사항:** [Node.js](https://nodejs.org/) `20+` (Node `24.x` 기준 개발 및 검증), Windows 10/11 x64.

```bash
git clone https://github.com/khanhle1306uet/Mineradio-Global.git
cd Mineradio-Global
npm install
npm start
```

Windows NSIS 설치 파일(`dist/Mineradio-Global-3.0.0-Setup.exe`) 빌드:

```bash
npm run build:win
```

정적 검사 및 단위 테스트 실행:

```bash
node scripts/quick-check.js
```

---

## 아키텍처

```mermaid
flowchart LR
  subgraph Electron["Electron 데스크톱 호스트 (desktop/main.js)"]
    DWM["Windows WorkerW / DWM 데스크톱 모드"]
    IPC["신뢰 기반 IPC 브리지 & 창 수명주기"]
    LYR["반투명 데스크톱 가사 창"]
  end

  subgraph Backend["로컬 Node.js 엔진 (server.js)"]
    REG["통합 프로바이더 레지스트리"]
    SSRF["SSRF DNS 리바인딩 가드 & HLS 루프백 프록시"]
    YTDLP["SHA-256 검증 yt-dlp 리졸버"]
    DJ["BPM / 비트맵 분석기"]
  end

  subgraph Providers["글로벌 음악 & 라디오 프로바이더"]
    P1["YT Music / SoundCloud / Audius"]
    P2["Deezer / JioSaavn / NhacCuaTui"]
    P3["Radio Browser (30,000+ FM) / LRCLIB"]
    P4["Spotify (선택) & 로컬 FLAC"]
  end

  subgraph Renderer["렌더러 UI & 3D 스테이지 (public/)"]
    THREE["Three.js 3D 파티클 & 시네마 카메라"]
    FX["Visual FX 콘솔 & 3D 셸프"]
    I18N["6개 언어 라이브 i18n 엔진"]
    PERF["스마트 GPU 티어링 & Ultra-Lite 2D"]
  end

  Electron <-->|contextIsolation IPC| Renderer
  Renderer <-->|127.0.0.1 HTTP + Audio Stream| Backend
  REG --> Providers
  SSRF --> Providers
  YTDLP --> P1
```

---

## 보안 강화

Mineradio Global v3.0.0은 네트워크 프록시, 외부 바이너리, Electron IPC 전반에 심층 방어를 적용합니다:

- **SSRF DNS 리바인딩 방지 및 HLS 루프백 프록시**: 오디오/HLS 프록시 라우트는 연결 전 URL 검증 및 DNS 조회(`dns.lookup(..., { all: true })`)를 수행하여 루프백, 링크-로컬, RFC 1918 사설 IP 및 멀티캐스트 대역을 차단합니다.
- **Fail-Closed `yt-dlp` SHA-256 검증**: 온디맨드 다운로드된 `yt-dlp` 바이너리는 실행 전 공식 `SHA2-256SUMS` 해시와 실행 파일 매직 바이트를 검증하며, 불일치 시 즉시 중단됩니다.
- **DOM XSS 방어 & IPC 신뢰 경계**: 브라우저 창은 `contextIsolation: true`와 엄격한 IPC 송신자 검증을 강제하며, 선택형 사용자 토큰/쿠키는 로컬에만 저장됩니다.

자세한 내용은 [SECURITY.md](../../SECURITY.md) 및 [PRIVACY.md](../../PRIVACY.md)를 참고하세요.

---

## Star History

<p align="center">
  <a href="https://star-history.com/#khanhle1306uet/Mineradio-Global&Date">
    <img src="https://api.star-history.com/svg?repos=khanhle1306uet/Mineradio-Global&type=Date" alt="Star History Chart" width="85%" />
  </a>
</p>

---

## 기여하기

버그 제보, 기능 제안, 번역 개선, 새로운 무인증 프로바이더 추가 등 모든 기여를 환영합니다!

- 개발 환경 설정 및 테스트 실행 방법은 [CONTRIBUTING.md](../../CONTRIBUTING.md)를 확인하세요.
- 참여 전 [CODE_OF_CONDUCT.md](../../CODE_OF_CONDUCT.md)를 읽어주세요.
- [버그 리포트](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=bug_report.yml), [기능 요청](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=feature_request.yml), 또는 [프로바이더 요청](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=provider_request.yml)을 등록할 수 있습니다.

---

## 원작자 및 크레딧

**Mineradio Global**은 **Khanh Le ([@khanhle1306uet](https://github.com/khanhle1306uet))**가 유지보수하며, **XxHuberrr**가 제작한 오리지널 **[Mineradio](https://github.com/XxHuberrr/Mineradio-paused)**의 비주얼 디렉션, MR 로고, 3D 파티클 스테이지 및 시네마 카메라 아키텍처를 기반으로 발전했습니다.

초기 비주얼 방향성과 `emily` 프리셋 공동 제작자인 **emily**, 업스트림 커뮤니티 기여자(**SLYysl/cuefield-mineradio**, **ww085213/Mineradio-LX-Music**, **Wx2yZx/Mineradio-Qishui-QR-Login**), 그리고 초기 테스터분들께 감사드립니다. 전체 라이선스 및 저작권 고지는 [NOTICE.md](../../NOTICE.md) 및 [docs/THIRD_PARTY_PORTS.md](../THIRD_PARTY_PORTS.md)에서 확인할 수 있습니다.

---

## 라이선스

**GNU General Public License v3.0 (`GPL-3.0-only`)** 라이선스를 따릅니다. 전문은 [LICENSE](../../LICENSE)를 확인하세요.

> Mineradio Global은 독립적인 오픈소스 클라이언트이며 YouTube Music, SoundCloud, Audius, Deezer, JioSaavn, NhacCuaTui, Spotify 또는 어떠한 라디오 방송사와도 제휴 관계가 없습니다. 각 서드파티 서비스의 이용 약관 및 저작권 규정 준수 책임은 사용자에게 있습니다.
