<p align="center">
  <img src="../assets/banner.svg" alt="Mineradio Global Banner" width="100%" />
</p>

<h1 align="center">Mineradio Global</h1>

<p align="center">
  <strong>Reproductor Inmersivo de Música 3D para Windows y Radio Visual Global • 6 Idiomas • 8+ Plataformas</strong>
</p>

<p align="center">
  <a href="../../README.md">English</a> |
  <a href="README.vi.md">Tiếng Việt</a> |
  <a href="README.ja.md">日本語</a> |
  <a href="README.ko.md">한국어</a> |
  <a href="README.zh.md">中文</a> |
  <strong>Español</strong>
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

**Mineradio Global** transforma tu escritorio de Windows en un escenario audiovisual 3D en tiempo real. Construido sobre Electron, Three.js y WebAudio, combina **streaming musical global sin registro**, **más de 30.000 emisoras FM y de radio por internet en vivo**, **escenarios de partículas 3D sincronizados con el ritmo**, **letras flotantes 3D y de escritorio**, **modo de escritorio DWM compatible con Wallpaper Engine** y **escalado inteligente de GPU hasta 120 FPS**, con cambio instantáneo entre **6 idiomas**.

---

## Galería Visual

| Panel Principal (Home Dashboard) | Escenario 3D y Letras Flotantes |
| :---: | :---: |
| ![Mineradio Global Home Dashboard](../assets/screenshots/home-en.png) | ![3D Particle Stage and Floating Lyrics](../assets/screenshots/stage-3d-lyrics.png) |
| **Radio Global en Vivo y Descubrimiento** | **Consola de Efectos Visuales (FX Console)** |
| ![Global Radio Browser and Providers](../assets/screenshots/global-radio.png) | ![Visual FX Console](../assets/screenshots/fx-console.png) |

<p align="center">
  <img src="../assets/readme/cinema-beat-smoke.png" alt="Beat-Synced Cinema Camera Stage" width="92%" />
  <br />
  <sub><em>Cámara Cinematográfica Sincronizada al Ritmo y Escenario de Partículas de Humo</em></sub>
</p>

---

## Características Principales

- **8+ Proveedores Globales y 30.000+ Emisoras de Radio FM sin Autenticación**
  Reproduce al instante sin cuentas obligatorias: **YouTube Music**, **SoundCloud**, **Audius**, **Deezer**, **JioSaavn**, **NhacCuaTui**, **LRCLIB** (letras sincronizadas) y **Radio Browser** (más de 30.000 estaciones FM/online mundiales por país y género), además de integración opcional con **Spotify** y bibliotecas locales **FLAC/MP3/WAV**.
- **Escenarios y Presets de Partículas 3D en Tiempo Real**
  Campos de partículas Three.js acelerados por GPU (`emily`, Requiem, Galaxy, Vinyl, Planet, Cylinder, Void) reactivos a la energía de frecuencias, mapas de BPM y profundidad de carátulas.
- **Letras Flotantes 3D, Letras de Escritorio y Cámara Cinematográfica**
  Letras 3D nítidas con carga de texturas por presupuesto de fotogramas, ventana translúcida de Letras de Escritorio con bloqueo de clics y movimiento de cámara sincronizado al ritmo.
- **Wallpaper Engine y Modo Escritorio Completo de Windows**
  Integración nativa con `WorkerW` DWM de Windows para ejecutar Mineradio detrás de los iconos del escritorio como fondo musical interactivo, junto con indexación local de escenas y videos de Wallpaper Engine.
- **Consola Visual FX y Estantería 3D de Playlists**
  Ajusta densidad de partículas, brillo, vibración de cámara, paletas de color, aberración cromática del cristal y 4 ranuras de guardado personalizadas — además de una estantería 3D giratoria con clic derecho.
- **Cambio en Vivo entre 6 Idiomas (`EN` / `VI` / `JA` / `KO` / `ZH` / `ES`)**
  Detección automática del idioma del sistema operativo y cambio instantáneo sin pérdidas entre inglés, vietnamita, japonés, coreano, chino y español sin interrumpir la música.
- **Escalado Inteligente de GPU + Modo 2D Ultra-Lite**
  Optimizado tanto para portátiles con gráficos integrados como para monitores de alta tasa de refresco, eliminando desenfoques ocultos en reposo mientras conserva el 100% del efecto cristal esmerilado activo.

---

## Benchmarks de Rendimiento Verificados

Medido en vivo en **Intel Core i5-1334U / Intel UHD Graphics (GPU integrada, Windows 11 x64)**:

| Escenario | Antes | Mineradio Global v3.0.0 | Mejora y Notas |
| --- | :---: | :---: | --- |
| **Inicio en Reposo (Home Idle)** | `34.9 FPS` | **`120.3 FPS`** | **+244.7%** — `-100%` desenfoques ocultos en reposo |
| **Reproducción Activa 3D + Letras** | `18.9 FPS` | **`49.8 FPS`** | **+163.5%** — Mantiene el 100% del cristal esmerilado y partículas |
| **Modo 2D Ultra-Lite** | — | **`120.4 FPS`** | Alternativa 2D sin WebGL para máximo ahorro de GPU/CPU y batería |

---

## Inicio Rápido

### Opción 1 — Instalador Windows en 1 Clic (Recomendado)

1. Descarga **`Mineradio-Global-3.0.0-Setup.exe`** desde [GitHub Releases](https://github.com/khanhle1306uet/Mineradio-Global/releases/latest).
2. Opcionalmente verifica la suma SHA-256 usando el archivo `SHA256SUMS.txt` de la release.
3. Ejecuta el instalador (se instala por defecto de forma segura en una carpeta dedicada `Mineradio` en una unidad distinta a `C:` si está disponible, o en `C:\Mineradio`) e inicia **Mineradio Global**.

> [!NOTE]
> Los instaladores Electron independientes sin firma comercial pueden mostrar un aviso de Windows SmartScreen en la primera ejecución. Descarga siempre únicamente desde la página oficial de Releases de `khanhle1306uet/Mineradio-Global`.

### Opción 2 — Ejecutar y Compilar desde el Código Fuente

**Requisitos:** [Node.js](https://nodejs.org/) `20+` (desarrollado y verificado en Node `24.x`), Windows 10/11 x64.

```bash
git clone https://github.com/khanhle1306uet/Mineradio-Global.git
cd Mineradio-Global
npm install
npm start
```

Para compilar el instalador NSIS de Windows (`dist/Mineradio-Global-3.0.0-Setup.exe`):

```bash
npm run build:win
```

Para ejecutar las comprobaciones estáticas y pruebas unitarias:

```bash
node scripts/quick-check.js
```

---

## Arquitectura

```mermaid
flowchart LR
  subgraph Electron["Host de Escritorio Electron (desktop/main.js)"]
    DWM["Windows WorkerW / Modo Escritorio DWM"]
    IPC["Puente IPC de Confianza y Ciclo de Ventanas"]
    LYR["Ventana Translúcida de Letras de Escritorio"]
  end

  subgraph Backend["Motor Local Node.js (server.js)"]
    REG["Registro Unificado de Proveedores"]
    SSRF["Protección SSRF DNS-Rebinding y Proxy Loopback HLS"]
    YTDLP["Resolvedor yt-dlp Verificado con SHA-256"]
    DJ["Analizador de BPM / Beatmap"]
  end

  subgraph Providers["Proveedores Globales de Música y Radio"]
    P1["YT Music / SoundCloud / Audius"]
    P2["Deezer / JioSaavn / NhacCuaTui"]
    P3["Radio Browser (30.000+ FM) / LRCLIB"]
    P4["Spotify (Opcional) y FLAC Local"]
  end

  subgraph Renderer["Interfaz Renderer y Escenario 3D (public/)"]
    THREE["Partículas 3D Three.js y Cámara Cinema"]
    FX["Consola Visual FX y Estantería 3D"]
    I18N["Motor i18n en Vivo de 6 Idiomas"]
    PERF["Escalado Inteligente GPU y Ultra-Lite 2D"]
  end

  Electron <-->|contextIsolation IPC| Renderer
  Renderer <-->|127.0.0.1 HTTP + Audio Stream| Backend
  REG --> Providers
  SSRF --> Providers
  YTDLP --> P1
```

---

## Endurecimiento de Seguridad

Mineradio Global v3.0.0 implementa defensa en profundidad en sus proxies de red, binarios externos y comunicación IPC:

- **Protección SSRF contra DNS-Rebinding y Proxy Loopback HLS**: Las rutas proxy salientes validan URLs y resuelven DNS (`dns.lookup(..., { all: true })`) antes de conectar, bloqueando direcciones loopback, link-local, rangos privados RFC 1918 y multicast.
- **Verificación Fail-Closed SHA-256 para `yt-dlp`**: Los binarios `yt-dlp` descargados bajo demanda se verifican frente al archivo oficial `SHA2-256SUMS` y cabeceras ejecutables antes de ejecutarse; cualquier discrepancia aborta el proceso.
- **Prevención de DOM XSS y Límites de Confianza IPC**: Las ventanas aplican `contextIsolation: true`, validación estricta del remitente IPC y almacenamiento exclusivamente local para cookies o tokens opcionales.

Consulta [SECURITY.md](../../SECURITY.md) y [PRIVACY.md](../../PRIVACY.md) para más detalles.

---

## Historial de Estrellas

<p align="center">
  <a href="https://star-history.com/#khanhle1306uet/Mineradio-Global&Date">
    <img src="https://api.star-history.com/svg?repos=khanhle1306uet/Mineradio-Global&type=Date" alt="Star History Chart" width="85%" />
  </a>
</p>

---

## Contribuir

¡Las contribuciones, reportes de errores, traducciones y nuevos proveedores sin registro son bienvenidos!

- Lee [CONTRIBUTING.md](../../CONTRIBUTING.md) para configuración, estándares de código y pruebas.
- Revisa nuestro [CODE_OF_CONDUCT.md](../../CODE_OF_CONDUCT.md) antes de participar.
- Abre un [Reporte de Error](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=bug_report.yml), [Solicitud de Función](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=feature_request.yml) o [Solicitud de Proveedor](https://github.com/khanhle1306uet/Mineradio-Global/issues/new?template=provider_request.yml).

---

## Atribución Upstream y Créditos

**Mineradio Global** es mantenido por **Khanh Le ([@khanhle1306uet](https://github.com/khanhle1306uet))** y se basa en el proyecto original **[Mineradio](https://github.com/XxHuberrr/Mineradio-paused)** creado por **XxHuberrr**, cuya dirección visual, logotipo MR, escenarios de partículas 3D y sistema de cámara cinematográfica hicieron posible este proyecto.

Agradecemos también a **emily** (cocreadora de la dirección visual inicial y del preset `emily`), a los colaboradores de la comunidad (**SLYysl/cuefield-mineradio**, **ww085213/Mineradio-LX-Music**, **Wx2yZx/Mineradio-Qishui-QR-Login**) y a los primeros testers. Todas las atribuciones de terceros constan en [NOTICE.md](../../NOTICE.md) y [docs/THIRD_PARTY_PORTS.md](../THIRD_PARTY_PORTS.md).

---

## Licencia

Publicado bajo la licencia **GNU General Public License v3.0 (`GPL-3.0-only`)**. Consulta [LICENSE](../../LICENSE) para ver el texto completo.

> Mineradio Global es un cliente de código abierto independiente y no está afiliado a YouTube Music, SoundCloud, Audius, Deezer, JioSaavn, NhacCuaTui, Spotify ni a ninguna emisora de radio. Los usuarios son responsables de cumplir los términos de servicio y normativas de derechos de autor de cada servicio externo.
