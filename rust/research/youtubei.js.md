# `ytmusic-api.js` & `youtubei.js` v18 Research Report for Pure-Rust Port

> Scope: `d:\Mineradio\ytmusic-api.js`, `d:\Mineradio\tests\ytmusic-api.test.js`, `d:\Mineradio\server.js` (lines 2838–2936 + related callers), `d:\Mineradio\providers-registry.js`, `C:\Users\ADMIN\.agents\skills\rust-anything\languages\typescript.md`, `d:\Mineradio\rust\RULES.md`, and `d:\Mineradio\node_modules\youtubei.js` (`v18.3.0`).

---

## 1. Exact Exported Functions, Signatures & Runtime Surface

Source: `d:\Mineradio\ytmusic-api.js` (lines 1381–1410).

### 1.1 Public Exports (`module.exports`)

| Export | JS Signature | Behavior & Return Shape |
|---|---|---|
| `extractVideoId` | `(idOrUrl: unknown) => string \| null` | Accepts raw 11-char ID (`/^[A-Za-z0-9_-]{11}$/`) or `http:`/`https:` URL on `ALLOWED_YT_HOSTS` (`youtu.be/<id>`, `?v=<id>`, or `/embed\|shorts\|live\|v\|watch/<id>`). Returns `null` on invalid/non-string/injection inputs. |
| `extractPlaylistId` | `(idOrUrl: unknown) => string \| null` | Accepts raw playlist ID (`/^[A-Za-z0-9_-]{8,128}$/`) or `http:`/`https:` URL on `ALLOWED_YT_HOSTS` (`?list=<id>` or `/playlist/<id>`). Returns `null` otherwise. |
| `extractAlbumId` | `(idOrUrl: unknown) => string \| null` | Same as `extractPlaylistId`, additionally accepting `/browse/<id>` path segments on `ALLOWED_YT_HOSTS`. |
| `mapYtMusicTrack` | `(raw: unknown) => Track \| null` | Maps `MusicResponsiveListItem`, `MusicTwoRowItem`, `PlaylistPanelVideo`, `CompactVideo`, `LockupView` etc. into unified track schema; returns `null` for `Message`, `MusicNavigationButton`, `item_type` in `['playlist', 'album', 'artist']`, or missing valid 11-char `videoId`. |
| `searchYtMusic` | `async (query: unknown, options?: { type?: string; limit?: number; offset?: number; continuation?: Promise<any> }) => { songs: Track[]; playlists: PlaylistSummary[]; hasMore: boolean }` | Empty/whitespace `query` returns `{ songs: [], playlists: [], hasMore: false }` immediately without initializing InnerTube. `limit` clamped to `[1, 100]` (default `20`), `offset >= 0` (default `0`). Follows up to 3 continuations when `collectedNodes.length < offset + limit`. |
| `getYtMusicHome` | `async (options?: { limit?: number }) => { dailySongs: Track[]; playlists: PlaylistSummary[]; charts: Track[] }` | `limit` clamped to `[1, 50]` (default `20`). Calls `getHomeFeed()` and `getExplore()` concurrently (`Promise.allSettled`). Falls back to `searchYtMusic('V-Pop Hits Việt Nam', { type: 'song', limit: 15 })` if `dailySongs.length < 6` and `searchYtMusic('Top Hits V-Pop Global', { type: 'playlist', limit: 10 })` if `playlists.length < 4`; pads `charts` from `dailySongs` if `charts.length < 6`. |
| `getYtMusicSongUrl` | `async (videoIdOrUrl: unknown, options?: { skipCache?: boolean; forceRefresh?: boolean; preferYoutubei?: boolean; forceYoutubei?: boolean; forceYtDlp?: boolean; quality?: string }) => StreamResult` | Validates `videoId` **before** touching cache/InnerTube/`yt-dlp` (throws `YTMUSIC_INVALID_VIDEO_ID`). Checks 15-min `streamCache`, deduplicates concurrent callers via `streamInflight` map, resolves via `yt-dlp` primary + `youtubei` fallback (unless `preferYoutubei`/`forceYoutubei`/`forceYtDlp`), probes candidate with `Range: bytes=0-`, caches & returns copy. |
| `getYtMusicLyric` | `async (videoIdOrUrl: unknown) => { lrc: string; tlyric: string; klyric: string; plainLyrics: string; synced: boolean; source: 'ytmusic' }` | Validates `videoId` first (throws `YTMUSIC_INVALID_VIDEO_ID`). Swallows errors from `yt.music.getLyrics(videoId)` and returns `{ lrc: '', tlyric: '', klyric: '', plainLyrics, synced: false, source: 'ytmusic' }`. |
| `getYtMusicPlaylist` | `async (idOrUrl: unknown, options?: { limit?: number }) => { playlist: PlaylistMeta; tracks: Track[] }` | Validates `playlistId` first (throws `YTMUSIC_INVALID_PLAYLIST_ID`). `limit` clamped `[1, 200]` (default `100`). Calls `yt.music.getPlaylist(playlistId)`; if missing/empty, falls back to `yt.getPlaylist(playlistId.replace(/^VL/, ''))`. |
| `getYtMusicAlbum` | `async (idOrUrl: unknown, options?: { limit?: number }) => { album: AlbumMeta; songs: Track[] }` | Validates `albumId` first (throws `YTMUSIC_INVALID_ALBUM_ID`). `limit` clamped `[1, 200]` (default `80`). Calls `yt.music.getAlbum(albumId)`; if empty/throws, falls back to `getYtMusicPlaylist(albumId, { limit })`. |
| `searchYtMusicPodcasts` | `async (query: unknown, limit?: number) => { items: Track[] }` | Defaults empty query to `'podcast'`, `limit` clamped `[1, 50]` (default `15`). Tries `searchYtMusic(q, { type: 'podcast', limit })` -> `searchYtMusic(fallbackQuery, { type: 'video', limit })` -> `searchYtMusic(fallbackQuery, { type: 'song', limit })`, where `fallbackQuery = /podcast\|radio\|mix\|dj/i.test(q) ? q : '${q} podcast'`. |
| `getYtMusicHotPodcasts` | `async (limit?: number) => { items: Track[] }` | `limit` clamped `[1, 50]` (default `15`). Queries `['podcast vietnam', 'lofi chill mix radio']` sequentially via `searchYtMusicPodcasts`, stops once `collected.length >= maxItems`, dedupes by `id`. |
| `resolveYtDlpBinary` | `async () => string` | Priority: (1) `MINERADIO_YTDLP_PATH` if exists, (2) cached binary in `getDefaultYtDlpCacheDir()` passing `isValidExistingYtDlpFile`, (3) `where.exe`/`which yt-dlp` (3s timeout), (4) `runtime.ensureYtDlpBinary \|\| ensureYtDlpBinary`. |
| `ensureYtDlpBinary` | `async () => string` | Reuses valid cached binary or deletes corrupt file; downloads from GitHub `yt-dlp/yt-dlp` releases (`30s` timeout), validates `>= 1 MiB` + magic bytes (`MZ` on win32, `\x7fELF` or `#!` on POSIX), fetches `SHA2-256SUMS` (`8s` timeout), verifies SHA-256 unless `MINERADIO_YTDLP_ALLOW_UNVERIFIED === '1'`, writes atomically via temp file + `.sha256` sidecar + `0755` chmod on non-win32. |

### 1.2 `_test` Exports (Unit-Test & Hook Surface)

`module.exports._test` exposes:
- `runtime`: mutable hook object (`importYoutubei`, `fetch`, `execFile`, `resolveYtDlpBinary`, `ensureYtDlpBinary`)
- `streamCache`: `Map<string, { expiresAt: number; value: StreamResult }>`
- `probeStreamUrl(url)` -> `Promise<{ ok: boolean; status: number; bytesRead?: number }>`
- `getInnertube()` -> cached `Promise<Innertube>` with single automatic retry on creation failure
- `resetRuntimeForTests()` -> clears `innertubePromise`, `streamCache`, `streamInflight` and restores default `runtime` hooks
- `getDefaultYtDlpCacheDir()` -> `MINERADIO_YTDLP_CACHE_DIR` > `MINERADIO_USER_DATA_DIR/bin` > `(LOCALAPPDATA||APPDATA)/Mineradio/bin` > `os.tmpdir()/mineradio-bin`
- `isValidYtDlpBinaryBuffer(buffer, platform)`
- `isValidExistingYtDlpFile(filePath, platform)`
- `parseSha256SumsForFile(sumsText, fileName)`
- `setInnertubePromise(p)` -> injects mock `Innertube` promise directly

### 1.3 Downstream Callers in `server.js` & `providers-registry.js`

- `server.js` lines 2838–2935:
  - `GET /api/ytmusic/search`: reads `keywords`/`q`, `type` (`'song'`), `limit` clamped `[1, 50]`, `offset >= 0`. Normalizes songs via `normalizeTrackWithProvider(t, 'ytmusic')` and returns `{ provider: 'ytmusic', songs, playlists, offset, limit, nextOffset, hasMore }` (500 on error).
  - `GET /api/ytmusic/song/url`: reads `id`/`url`, `quality` (`'exhigh'`), `forceRefresh === '1'`. Returns 400 `{ provider: 'ytmusic', url: '', error: 'Thiếu ID hoặc URL video YouTube Music.' }` when empty; merges `{ provider: 'ytmusic', id, playable: Boolean(data?.url) }`; returns 500 with `error: err.code || err.message` on failure.
  - `GET /api/ytmusic/lyric`: calls `registry.resolveUnifiedLyrics({ provider: 'ytmusic', id, name, artist, album, duration })` (which tries `lrclib` -> `nct` search -> `ytmusic.getYtMusicLyric(songId)` in `providers-registry.js` lines 461–476) and formats via `formatLyricContract`.
  - `GET /api/ytmusic/home`: `limit` clamped `[1, 50]` (default `20`), returns `{ provider: 'ytmusic', ...data }` (500 on error).
  - `GET /api/ytmusic/playlist/tracks`: requires `id`/`url` (400 if missing), calls `getYtMusicPlaylist(id, { limit: Math.max(100, limit + offset) })`, slices normalized tracks via `sliceItems(normalized, offset, limit)` (500 on error).
- Other `server.js` callers: `/api/discover/home` (lines 1532–1644), `/api/search` (lines 1672–1788), `/api/weather/recommend` (line 2199), `/api/song/url` (line 2342), `/api/podcast/*` (lines 3891–3967), `/api/playlist/tracks` (line 4090), `/api/album/detail` (line 4218).
- `providers-registry.js`: calls `mod.searchYtMusic(query, limit)` (passing a number `limit` rather than options object—note `options = {}` in `ytmusic-api.js` handles `Number(options.limit || 20)` so passing a number silently defaults `limit` to `20`!) and `mod.getYtMusicSongUrl(songId, options)`.

---

## 2. Exact InnerTube HTTP Endpoints, Headers, Client Payloads & JSON Schemas

Derived directly from `d:\Mineradio\node_modules\youtubei.js` (`v18.3.0`): `Constants.js`, `Session.js`, `HTTPClient.js`, `Actions.js`, `Music.js`, `Innertube.js`, `ProtoUtils.js`, `params.js`, and parser classes.

### 2.1 Base URLs & Session Bootstrap

When `ytmusic-api.js` calls `Innertube.create({ lang: 'vi', location: 'VN', retrieve_player: false })` (`ytmusic-api.js` line 201):
1. **No player JS download** (`retrieve_player: false` skips `Player.create`).
2. **Session bootstrap (`Session.#getSessionData`, `Session.js` lines 226–273)**:
   - `GET https://www.youtube.com/sw.js_data`
   - Headers: `Accept-Language: vi`, `User-Agent: <desktop Chrome UA>`, `Accept: */*`, `Referer: https://www.youtube.com/sw.js`, `Cookie: PREF=tz=<tz>;VISITOR_INFO1_LIVE=<11-char random>;`
   - Response starts with `)]}'\n` (5-char XSSI prefix); `JSON.parse(text.substring(5))` yields `ytcfg = data[0][2]`, `[[device_info], api_key] = ytcfg`, with `visitorData = device_info[13]`, `clientVersion = device_info[16]`, etc.
   - **Local fallback** if `/sw.js_data` fails (`Session.js` lines 133–164): `visitorData` is locally encoded via `VisitorData` protobuf (`field 1 string id = 11 random chars`, `field 5 int32 timestamp = unix_secs`), base64url-encoded (`+`->`-`, `/`->`_`) and percent-encoded (`ProtoUtils.encodeVisitorData`).
3. **Config fetch (`Session.js` lines 174–209)**:
   - `POST https://www.youtube.com/youtubei/v1/config?prettyPrint=false`
   - Body: `{ "context": <session.context> }`
   - Extracts `coldConfigData`, `coldHashData`, `hotHashData` into `context.client.configInfo` (for `WEB` client; deleted for non-`WEB` clients in `HTTPClient.#adjustContext`).
   - Note: for a pure-Rust client targeting `WEB_REMIX` (`YTMUSIC`) and `iOS`, `/config` is optional; a locally generated `VisitorData` (or cached `/sw.js_data` `visitorData`) is sufficient, though calling `/sw.js_data` once per session (with local protobuf fallback) gives authentic Google-issued `visitorData` and avoids bot heuristics.

### 2.2 InnerTube Request URL, Headers & Client Contexts

All InnerTube RPC calls in `youtubei.js` v18.3.0 (`HTTPClient.js` lines 17–29, 124–265; `Constants.js` lines 24–143) go to:
- **URL**: `https://www.youtube.com/youtubei/v1/<endpoint>?prettyPrint=false&alt=json`
  (Note: `music.youtube.com/youtubei/v1/<endpoint>` also works for `WEB_REMIX`, while `youtubei.js` v18.3.0 specifically sends to `https://www.youtube.com/youtubei/v1/...` with `Origin: https://www.youtube.com`!)
- **Method**: `POST`, `Content-Type: application/json`

**Common Headers** (`HTTPClient.js` lines 40–58, 124–137):
```http
Accept: */*
Accept-Language: *
Content-Type: application/json
X-Goog-Visitor-Id: <visitorData>
X-Youtube-Client-Name: <CLIENT_NAME_ID>
X-Youtube-Client-Version: <clientVersion>
User-Agent: <client User-Agent>
Origin: https://www.youtube.com
```
Additional Android header when `clientName` is `ANDROID` or `ANDROID_MUSIC`:
`X-GOOG-API-FORMAT-VERSION: 2`

**Client Profiles from `Constants.js` (`v18.3.0`)**:

| Logical Client | `client.clientName` | `X-Youtube-Client-Name` | `client.clientVersion` | Extra `context.client` / Header Fields |
|---|---|---|---|---|
| `YTMUSIC` (Music ops) | `"WEB_REMIX"` | `"67"` | `"1.20250219.01.00"` | Desktop `platform: "DESKTOP"`, `hl: "vi"`, `gl: "VN"`, `visitorData`, `timeZone`, `utcOffsetMinutes`. `Actions.execute` also sets top-level `"isAudioOnly": true`. |
| `WEB` (fallback `getPlaylist`, `getBasicInfo`/`getInfo`) | `"WEB"` | `"1"` | `"2.20260623.01.00"` | Desktop `platform: "DESKTOP"`, `hl: "vi"`, `gl: "VN"`, `browserName: "Chrome"`, `osName: "Windows"`, `osVersion: "10.0"`, `configInfo` if present. |
| `IOS` (primary `youtubei` audio `getBasicInfo`) | `"iOS"` | `"5"` | `"20.11.6"` | `deviceMake: "Apple"`, `deviceModel: "iPhone10,4"`, `osName: "iOS"`, `osVersion: "16.7.7.20H330"`, `platform: "MOBILE"`, `User-Agent: "com.google.ios.youtube/20.11.6 (iPhone10,4; U; CPU iOS 16_7_7 like Mac OS X)"`. Omit `browserName`/`browserVersion`/`configInfo`. |
| `ANDROID` (optional fallback) | `"ANDROID"` | `"3"` | `"21.03.36"` | `androidSdkVersion: 36`, `osName: "Android"`, `osVersion: "13"`, `platform: "MOBILE"`, `clientFormFactor: "SMALL_FORM_FACTOR"`, `User-Agent: "com.google.android.youtube/21.03.36(Linux; U; Android 16; en_US; SM-S908E Build/TP1A.220624.014) gzip"`, header `X-GOOG-API-FORMAT-VERSION: 2`. |

### 2.3 Exact Endpoints & Request Payloads Used by `ytmusic-api.js`

1. **`searchYtMusic` / `searchYtMusicPodcasts`** -> `POST /youtubei/v1/search?prettyPrint=false&alt=json` (`Music.js` lines 104–120, `Search.js` lines 51–59)
   - Initial request (`WEB_REMIX`, `isAudioOnly: true`):
     ```json
     { "context": { "client": { ... } }, "query": "<q>", "params": "<optional_filter_params>", "isAudioOnly": true }
     ```
   - Exact protobuf-encoded `params` values generated by `youtubei.js/dist/protos/generated/misc/params.js` (`SearchFilter.encode({ filters: { musicSearchType: { [type]: true } } })`):
     - `song`: `EgWKAQIIAQ%3D%3D` (raw base64 `EgWKAQIIAQ==`)
     - `video`: `EgWKAQIQAQ%3D%3D`
     - `album`: `EgWKAQIYAQ%3D%3D`
     - `artist`: `EgWKAQIgAQ%3D%3D`
     - `playlist`: `EgWKAQIoAQ%3D%3D`
     - `podcast`: `EgOKAQA%3D` (Note: `MusicSearchType` proto in `youtubei.js` v18.3.0 has no `podcast` field, so `type: 'podcast'` encodes an empty `musicSearchType` submessage; if filtered search returns nothing, `searchYtMusicPodcasts` falls back to `video` / `song`.)
   - Continuation request (`WEB_REMIX`, `isAudioOnly: true`):
     ```json
     { "context": { "client": { ... } }, "continuation": "<token>", "isAudioOnly": true }
     ```

2. **`getYtMusicHome`** -> `POST /youtubei/v1/browse?prettyPrint=false&alt=json` (`Music.js` lines 121–131)
   - Home feed: `{ "context": ..., "browseId": "FEmusic_home", "isAudioOnly": true }`
   - Explore: `{ "context": ..., "browseId": "FEmusic_explore", "isAudioOnly": true }`

3. **`getYtMusicPlaylist`** -> `POST /youtubei/v1/browse?prettyPrint=false&alt=json` (`Music.js` lines 151–157, `Innertube.js` lines 309–317)
   - Primary (`WEB_REMIX`): `browseId = playlistId.startsWith('VL') ? playlistId : 'VL' + playlistId`, `isAudioOnly: true`.
   - Fallback (`WEB`, `yt.getPlaylist`): `browseId = 'VL' + playlistId.replace(/^VL/, '')` (no `isAudioOnly`).
   - Continuation (`Playlist.js` lines 57–65): `POST /browse` with `"continuation": "<token>"` (up to `limit` items if paginating).

4. **`getYtMusicAlbum`** -> `POST /youtubei/v1/browse?prettyPrint=false&alt=json` (`Music.js` lines 144–150)
   - Primary (`WEB_REMIX`): `{ "context": ..., "browseId": "<MPR...>", "isAudioOnly": true }`.
   - Note: `youtubei.js` `Music.getAlbum` throws locally unless `album_id.startsWith('MPR') || album_id.startsWith('FEmusic_library_privately_owned_release')`, which triggers `ytmusic-api.js` fallback to `getYtMusicPlaylist(albumId, { limit })` (e.g. for `OLAK5uy_*` album IDs).

5. **`getYtMusicLyric`** -> 2-step RPC (`Music.js` lines 198–213)
   - Step 1: `POST /youtubei/v1/next?prettyPrint=false&alt=json` (`WEB_REMIX`, `isAudioOnly: true`) with `{ "context": ..., "videoId": "<videoId>", "isAudioOnly": true }`.
   - Locate tab in `contents.singleColumnMusicWatchNextResultsRenderer.tabbedRenderer.watchNextTabbedResultsRenderer.tabs[]` where `tabRenderer.endpoint.browseEndpoint.browseEndpointContextSupportedConfigs.browseEndpointContextMusicConfig.pageType === "MUSIC_PAGE_TYPE_TRACK_LYRICS"` and read `tabRenderer.endpoint.browseEndpoint.browseId` (typically `MPLYt_...`).
   - Step 2: `POST /youtubei/v1/browse?prettyPrint=false&alt=json` (`WEB_REMIX`, `isAudioOnly: true`) with `{ "context": ..., "browseId": "<lyrics_browse_id>", "isAudioOnly": true }`.
   - Extract text from `contents.sectionListRenderer.contents[0].musicDescriptionShelfRenderer.description.runs[].text` (joined). If `contents` is `messageRenderer`, lyrics are unavailable (`plainLyrics: ""`).

6. **`resolveViaYoutubei` (stream audio extraction)** -> `POST /youtubei/v1/player?prettyPrint=false&alt=json` (`Innertube.js` lines 69–103, `ytmusic-api.js` lines 976–1025)
   - Attempt 1 (`IOS` client), Attempt 2 (`WEB` client `getBasicInfo`), Attempt 3 (`WEB` client `getInfo` = `/player` + `/next` concurrently):
     ```json
     {
       "context": { "client": { ... } },
       "videoId": "<videoId>",
       "racyCheckOk": true,
       "contentCheckOk": true,
       "playbackContext": {
         "contentPlaybackContext": {
           "vis": 0,
           "splay": false,
           "lactMilliseconds": "-1"
         }
       }
     }
     ```
   - Notice: because `ytmusic-api.js` sets `retrieve_player: false`, `signatureTimestamp` is `undefined` and `format.decipher(undefined)` only returns `format.url || ""`. Therefore **only formats with a direct `url` field** (which `iOS` returns without `signatureCipher`, whereas `WEB` often uses `signatureCipher` + `n`-param throttling) succeed in `resolveViaYoutubei`.
   - `chooseFormat({ type: 'audio', quality: 'best' })` (`FormatUtils.js` lines 102–161) selects from `[...formats, ...adaptiveFormats]` where:
     - `has_audio` (`!!audioBitrate || !!audioQuality`), `!has_video` (`!qualityLabel`), `!has_text` (`!captionTrack`),
     - **CRITICAL DETAIL in `FormatUtils.js` line 129**: default `options.format` is `'mp4'`, so `format.mime_type.includes('mp4')` filters to `audio/mp4` (M4A/AAC, e.g. itag 140) unless no `format` filter is passed! And `is_original` prefers original audio track over dubbed/descriptive (`xtags` `acont`), then sorts descending by `bitrate` (`b.bitrate - a.bitrate`).

### 2.4 Raw InnerTube JSON Response Schemas

- **Search (`/search`)**:
  - Initial: `contents.tabbedSearchResultsRenderer.tabs[selected].tabRenderer.content.sectionListRenderer.contents[]`:
    - `musicShelfRenderer`: `{ title: { runs }, contents: [ { musicResponsiveListItemRenderer } ], continuations: [ { nextContinuationData: { continuation } } ] }`
    - `musicCardShelfRenderer` (top result)
  - Continuation: `continuationContents.musicShelfContinuation`: `{ contents: [ { musicResponsiveListItemRenderer } ], continuations: [ { nextContinuationData: { continuation } } ] }`
- **Home / Explore (`/browse` `FEmusic_home` / `FEmusic_explore`)**:
  - `contents.singleColumnBrowseResultsRenderer.tabs[selected].tabRenderer.content.sectionListRenderer.contents[]`:
    - `musicCarouselShelfRenderer`: `{ header: { musicCarouselShelfBasicHeaderRenderer: { title } }, contents: [ { musicTwoRowItemRenderer } | { musicResponsiveListItemRenderer } | { musicMultiRowListItemRenderer } | { musicNavigationButtonRenderer } ] }`
- **Playlist (`/browse` `VL...`)**:
  - YTMusic (`WEB_REMIX`):
    - Header: `contents.twoColumnBrowseResultsRenderer` or `header` memo containing `musicResponsiveHeaderRenderer` (`title`, `subtitle`, `secondSubtitle`, `thumbnail.musicThumbnailRenderer.thumbnail.thumbnails`) or `musicDetailHeaderRenderer` (`title`, `subtitle`, `secondSubtitle`, `thumbnail.croppedSquareThumbnailRenderer.thumbnail.thumbnails`).
    - Shelf: `musicPlaylistShelfRenderer`: `{ playlistId, contents: [ { musicResponsiveListItemRenderer } | { continuationItemRenderer } ], continuations: [ { nextContinuationData: { continuation } } ] }`.
  - YouTube `WEB` fallback (`yt.getPlaylist`):
    - `metadata.playlistMetadataRenderer.title`, `sidebar.playlistSidebarRenderer.items[0].playlistSidebarPrimaryInfoRenderer` (`stats[]`, `thumbnailRenderer`), `items[1].playlistSidebarSecondaryInfoRenderer.videoOwner.videoOwnerRenderer` (`title`/`navigationEndpoint`), and `playlistVideoListRenderer.contents[].playlistVideoRenderer` (`videoId`, `title`, `shortBylineText`, `thumbnail.thumbnails`, `lengthText`, `lengthSeconds`, `isPlayable`).
- **Album (`/browse` `MPR...`)**:
  - Header: `musicDetailHeaderRenderer` or `musicResponsiveHeaderRenderer` (`title`, `subtitle`, `straplineTextOne`, `thumbnail`).
  - Tracks: `musicShelfRenderer.contents[].musicResponsiveListItemRenderer` (note: album track items often omit `thumbnail` and `album`, so `getYtMusicAlbum` backfills `album`, `albumId`, `artist`, `artists`, and keeps track's `https://i.ytimg.com/vi/${videoId}/hqdefault.jpg` fallback if item has no thumbnail!).
- **Item Node Shapes**:
  - `musicResponsiveListItemRenderer`: `playlistItemData.videoId`, `navigationEndpoint.{watchEndpoint.videoId | browseEndpoint.browseId}`, `flexColumns[i].musicResponsiveListItemFlexColumnRenderer.text.runs[]` (each run may have `navigationEndpoint.browseEndpoint.{browseId, browseEndpointContextSupportedConfigs.browseEndpointContextMusicConfig.pageType}` or `watchEndpoint.videoId`), `fixedColumns[0]`, `thumbnail.musicThumbnailRenderer.thumbnail.thumbnails[]`, `overlay.musicItemThumbnailOverlayRenderer.content.musicPlayButtonRenderer.playNavigationEndpoint.watchEndpoint.videoId`.
  - `musicTwoRowItemRenderer`: `title.runs[]`, `subtitle.runs[]`, `navigationEndpoint.{watchEndpoint.videoId | browseEndpoint.browseId}`, `thumbnailRenderer.musicThumbnailRenderer.thumbnail.thumbnails[]`.
  - `lockupViewModel` (YouTube playlists/mixed items): `contentId`, `contentType`, `metadata.lockupMetadataViewModel.{title.content, metadata.contentMetadataViewModel.metadataRows[].metadataParts[].text}`, `contentImage.thumbnailViewModel.image.sources[]`.
- **Player (`/player`)**:
  - `playabilityStatus`: `{ status: "OK" | "ERROR" | "UNPLAYABLE" | "LOGIN_REQUIRED", reason }`
  - `videoDetails`: `{ videoId, title, lengthSeconds: "261", channelId, author, isLive }`
  - `streamingData`: `{ expiresInSeconds: "21540", formats: [...], adaptiveFormats: [{ itag, url, mimeType, bitrate, averageBitrate, contentLength, audioQuality, audioSampleRate, audioChannels, approxDurationMs, audioTrack, xtags, width, height, qualityLabel, captionTrack }], hlsManifestUrl, dashManifestUrl }`

---

## 3. Recommended Pure-Rust Crate Stack & Architecture Rationale

Aligned with `d:\Mineradio\rust\RULES.md`:

| Concern | Recommended Crate(s) | Notes |
|---|---|---|
| HTTP client & TLS | `reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls", "gzip"] }` | **Mandatory**: `default-features = false` + `rustls-tls` avoids native OpenSSL across Windows/Linux/macOS CI. Supports streaming byte-range probe (`bytes().await` or `chunk().await` on `Response`). |
| Async runtime & subprocess | `tokio = { version = "1", features = ["full"] }` (`tokio::process::Command`, `tokio::time::timeout`, `tokio::sync::Mutex/OnceCell`) | Direct `Command::new(bin).args(...)` (never `cmd /C` or `sh -c`), matching `execFile` without `shell`. |
| JSON & ordered maps | `serde`, `serde_json`, `indexmap = { version = "2", features = ["serde"] }` | Per `RULES.md`: use `IndexMap` wherever object key order reaches serialized JSON output. |
| URL & query parsing | `url = "2"` | WHATWG-compliant (`extractVideoId`, `extractPlaylistId`, `extractAlbumId`, `mime=` query inspection on stream URLs). |
| Regex | `regex = "1"`, `fancy-regex = "0.13"` | Use `(?i-u)` for JS `/i` without `/u` flag so ASCII word boundaries & case folding match V8; use `fancy-regex` if lookarounds/backreferences are introduced. |
| Crypto / Hashing / Base64 | `sha2 = "0.10"`, `base64 = "0.22"` | SHA-256 verification of `yt-dlp` binary against `SHA2-256SUMS` and `.sha256` sidecar; base64url encoding of `VisitorData` / search filter proto bytes (4–12 constant bytes, no protobuf codegen crate required!). |
| Errors & concurrency | `thiserror = "2"`, `dashmap` or `tokio::sync::RwLock<HashMap<...>>` | Typed error enum carrying exact JS error codes (`YTMUSIC_INVALID_VIDEO_ID`, etc.) + `streamCache` + `streamInflight` singleflight coalescing. |

### Why Pure InnerTube HTTP over `reqwest` Beats C/Complex Wrappers

1. **Zero C/C++/OpenSSL/V8 toolchain friction**: Wrappers embedding Deno/QuickJS/Node or `openssl-sys` (or `rusty_ytdl` pulling `openssl`/heavy parser trees) complicate cross-compilation and static Linux/macOS/Windows releases (`v4.0.0` 3-OS matrix). Pure `reqwest` + `rustls-tls` compiles cleanly on `windows-latest`, `ubuntu-latest`, `macos-latest`.
2. **Deterministic mocking & `rust-anything` compatibility**: `ytmusic-api.js` currently relies on `youtubei.js` (ESM-only dynamic `import('youtubei.js')` with ~200 parser classes + protobufs + internal `Platform.shim.fetch`). Modeling our Rust client around a small injectable `HttpTransport` trait (with `ReqwestTransport` in prod and mock/wiremock/replay transport in tests) makes every InnerTube call (`search`, `browse`, `next`, `player`, `probeStreamUrl`, `ensureYtDlpBinary`) 100% deterministic offline—something `youtubei.js`'s internal `Session.create()` network calls make brittle without hooking `runtime.importYoutubei` or `fetch`.
3. **Full control over `Range: bytes=0-` stream probing**: Chromium `<audio>` and `ytmusic-api.js` require an open-ended `Range: bytes=0-` `GET` probe reading at least 1 chunk (`bytesRead > 0`) and immediately cancelling/dropping the stream without downloading the whole track. `reqwest` gives direct chunk-level control via `resp.chunk().await` + `drop(resp)`.
4. **Minimal surface area**: `ytmusic-api.js` only uses 4 InnerTube endpoints (`/search`, `/browse`, `/next`, `/player`) plus optional `/sw.js_data`. Implementing typed `serde` structs or resilient JSON traversal for just these 4 endpoints is ~400–600 LOC of clean, auditable Rust vs porting all of `youtubei.js`.

---

## 4. `ytmusic-api.test.js` Behavior & Injectable Transport Design for `ytmusic-api-rs`

Source: `d:\Mineradio\tests\ytmusic-api.test.js` (lines 1–658).

### 4.1 Test Inventory & What Must Match 100%

| Test in `ytmusic-api.test.js` | Lines | Exact Assertions / Expectations |
|---|---|---|
| `testExtractVideoId` | 27–47 | Raw 11-char IDs (trimmed), `youtube.com/watch?v=`, `music.youtube.com/watch?v=`, `youtu.be/<id>`, `/shorts/<id>`, `/embed/<id>`. Rejects empty, `null`, `<11`, `>11`, `; rm -rf /`, `&& calc.exe`, `$(whoami)12`, `evil.example.com`, `watch?v=abc;calc`, `javascript:alert(1)`. |
| `testExtractPlaylistId` | 49–66 | Raw `PLL...`, `VLPLL...`, `music.youtube.com/playlist?list=...`, `youtube.com/watch?v=...&list=RD...`. Rejects `<8` chars, `;whoami`, `evil.example.com`, empty. |
| `testValidationBeforeExecution` | 68–84 | `getYtMusicSongUrl('bad;id')` -> `YTMUSIC_INVALID_VIDEO_ID`; `getYtMusicLyric('$(calc)')` -> `YTMUSIC_INVALID_VIDEO_ID`; `getYtMusicPlaylist('bad;list')` -> `YTMUSIC_INVALID_PLAYLIST_ID`; **must reject before any InnerTube/HTTP/yt-dlp call**. |
| `testMapYtMusicTrackShapes` | 86–206 | Verifies exact 15-key `Track` object (`id, provider, source, providerSongId, name, title, artist, artists, album, albumId, cover, picUrl, duration, dt, playable, url`) across `MusicResponsiveListItem`, `MusicTwoRowItem`, `PlaylistPanelVideo`, `CompactVideo` (`flex_columns` + `browseEndpointContextMusicConfig.pageType` runs), and `null` for `Message` / `item_type === 'playlist'` / `null`. |
| `testInnertubeAutoRecovery` | 208–225 | `getInnertube()` retries once when initial session creation fails (`attempts === 2` succeeds), resets cached promise on double failure. |
| `testProbeStreamUrlBehavior` | 227–268 | Sends `GET` with `Range: bytes=0-` and Chrome UA; reads first chunk (`bytesRead: 4`, `ok: true`, `status: 206`); returns `{ ok: false, status: 403 }` on 403. |
| `testStreamCacheAndYtDlpFallbacks` | 270–364 | **Case A**: `yt-dlp` primary succeeds (`--no-playlist`, `--no-warnings`, `--no-cache-dir`, `-g`, `-f bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio/best`, `https://www.youtube.com/watch?v=<id>`, **no shell**) -> probe 206 -> `mimeType: 'audio/webm'`, `engine: 'yt-dlp'` -> 2nd call hits `streamCache` (1 exec, 1 probe, 0 youtubei calls). **Case B**: `yt-dlp` stream returns 403 on `Range: bytes=0-` -> falls back to `youtubei` (`engine: 'youtubei'`, `url` passing probe 206). |
| `testGetYtMusicAlbum` | 437–516 | `extractAlbumId` (`/browse/MPRE...`), `getYtMusicAlbum('bad;album')` -> `YTMUSIC_INVALID_ALBUM_ID`. **Case A**: `getAlbum` returns `album` + `songs` inheriting `album.artist`, `album.name`, and `https://i.ytimg.com/vi/<id>/hqdefault.jpg` fallback cover. **Case B**: `getAlbum` fails -> falls back to `getYtMusicPlaylist` (`OLAK5uy_*`). |
| `testEnsureYtDlpBinaryHardening` | 518–632 | Env var dir priority (`MINERADIO_YTDLP_CACHE_DIR` -> `MINERADIO_USER_DATA_DIR/bin` -> `LOCALAPPDATA/Mineradio/bin` -> tmp); magic bytes (`MZ`, `\x7fELF`, `#!`) + `>= 1MB`; rejects `<1MB` (`YTDLP_DOWNLOAD_FAILED`), bad magic (`YTDLP_DOWNLOAD_FAILED`), missing `SHA2-256SUMS` (`YTDLP_CHECKSUM_UNAVAILABLE`), hash mismatch (`YTDLP_CHECKSUM_MISMATCH`); replaces corrupt file, writes `.sha256` sidecar, caches on 2nd call, invalidates if `.sha256` tampered. |
| `testLiveIntegration` | 366–435 | Live smoke test (skip or gate behind `MINERADIO_LIVE_TESTS=1` in offline CI): search, home, lyric, playlist, album, podcasts, hot podcasts, stream URL + open-Range >= 4096 bytes. |

### 4.2 Recommended Injectable Architecture for `ytmusic-api-rs`

To guarantee 100% offline deterministic tests, `rust-anything record/diff/gate` parity (including if a napi-rs `_test` bridge is temporarily active during Wave 0), and clean `app_record` / `app_replay`:

```rust
#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn post_json(&self, url: &str, headers: &[(String, String)], body: serde_json::Value)
        -> Result<(u16, serde_json::Value), YtMusicError>;
    async fn probe_range_zero(&self, url: &str, user_agent: &str)
        -> Result<ProbeResult, YtMusicError>;
    async fn fetch_bytes(&self, url: &str, timeout_ms: u64)
        -> Result<(u16, Vec<u8>), YtMusicError>;
    async fn fetch_text(&self, url: &str, timeout_ms: u64)
        -> Result<(u16, String), YtMusicError>;
}

#[async_trait]
pub trait ProcessRunner: Send + Sync {
    async fn exec(&self, bin: &str, args: &[String], timeout_ms: u64)
        -> Result<String, YtMusicError>;
}

pub struct YtMusicConfig {
    pub innertube_base_url: String,   // default "https://www.youtube.com/youtubei/v1" (overrideable via YTMUSIC_INNERTUBE_BASE_URL)
    pub ytdlp_release_base: String,   // default "https://github.com/yt-dlp/yt-dlp/releases/latest/download"
    pub lang: String,                 // "vi"
    pub location: String,             // "VN"
}
```

- **Unit tests & `rust-anything record`**: inject `MockHttpTransport` + `MockProcessRunner` into `YtMusicClient::new(config, transport, runner)` (or point `innertube_base_url` / `ytdlp_release_base` at an ephemeral `127.0.0.1:0` `axum`/mock HTTP server).
- **Important for `rust-anything` Wave 0 bridge**: If `ytmusic-api.js` is recorded via `rust-anything record`, note that `_test.runtime` hooks mutate module state in JS (`resetRuntimeForTests()`, `setInnertubePromise(...)`). Keep `mapYtMusicTrack`, `extractVideoId`, `extractPlaylistId`, `extractAlbumId`, `parseDurationToMs`, `pickBestThumbnail`, `isValidYtDlpBinaryBuffer`, `parseSha256SumsForFile` as **pure functions** so `rust-anything` can record & diff them directly with zero network side effects, and keep `YtMusicClient` injectable for integration/HTTP route tests.

---

## 5. Semantic Traps Checklist (JS -> Rust Parity)

1. **Exact Error Codes & Precedence**:
   - `YTMUSIC_INVALID_VIDEO_ID` (`getYtMusicSongUrl`, `getYtMusicLyric`)
   - `YTMUSIC_INVALID_PLAYLIST_ID` (`getYtMusicPlaylist`)
   - `YTMUSIC_INVALID_ALBUM_ID` (`getYtMusicAlbum`)
   - `YTMUSIC_INIT_FAILED` (Innertube init failure)
   - `YTMUSIC_NO_PLAYABLE_STREAM` (all resolvers failed)
   - `YTDLP_NO_STREAM_URL`, `YTDLP_STREAM_UNPLAYABLE`
   - `YTDLP_DOWNLOAD_FAILED`, `YTDLP_CHECKSUM_UNAVAILABLE`, `YTDLP_CHECKSUM_MISMATCH`
   - Validation **must** execute before cache lookup, Innertube init, or `yt-dlp` binary resolution (`testValidationBeforeExecution`).
   - In `server.js`, `/api/ytmusic/song/url` returns `err.code || err.message` on HTTP 500, while `/api/album/detail` returns HTTP **200** with `{ provider: 'unknown', album: null, songs: [], total: 0, error: err.message }` on catch (`server.js` line 4231)!

2. **Empty / Whitespace Queries & Fallback Defaults**:
   - `searchYtMusic("   ")` -> `{ songs: [], playlists: [], hasMore: false }` (returns immediately, does **not** throw or call InnerTube).
   - `searchYtMusicPodcasts("")` -> defaults query to `"podcast"` (not empty!).
   - `normalizeText`: collapses `/\s+/g` to single ASCII space `' '` and `.trim()`.

3. **Regex Semantics (`(?i-u)` & Word Boundaries with Vietnamese Diacritics)**:
   - `ytmusic-api.js` uses non-`u` JS regexes:
     - `isMetadataNoiseRun` (lines 280–289):
       - `/^[•·|,\-/]+$/`
       - `/^\d{1,2}(:\d{2}){1,2}$/`
       - `/^(song|video|album|playlist|podcast|episode|single|ep|bài hát|tập|danh sách phát)$/i`
       - `/(\blượt xem\b|\bviews?\b|\blượt phát\b|\bplays?\b|\bsubscribers?\b|\bngười đăng ký\b|\btrước\b|\bago\b)/i`
       - `/^\d{4}$/`
     - **CRITICAL TRAP**: In JS (non-`u`), `\w` is `[A-Za-z0-9_]` so `\b` only checks ASCII word chars (it matches between space/`t` in `lượt`, and `ư`/`ơ` are non-word chars in JS `\b`, wait: `l` and `t` at the outer edges of `lượt xem` and `trước` ARE ASCII `l`/`t`/`m`/`c`!). In Rust `regex`, Unicode mode (`u` flag) is **on by default**, which makes `\d` match Unicode digits and `(?i)` fold Unicode quirks (`ſ`/`s`, `K`/`k`). Per `rust/RULES.md`, always use `(?i-u)` or explicit ASCII classes `[0-9]` / `[A-Za-z0-9_-]`.
   - `trackCount` regex (lines 530 & 1215):
     `/(\d[\d.,]*)\s*(?:bản nhạc|bài hát|tracks?|songs?|videos?)/i` -> strip `[.,]` before parsing integer (`Number("1,200".replace(/[.,]/g, '')) === 1200`).
   - `VIDEO_ID_REGEX`: `^[A-Za-z0-9_-]{11}$` (use `\A...\z`, NOT `^...$` with `$` matching before trailing `\n` in Rust unless anchored cleanly; note `raw = idOrUrl.trim()` trims first!).
   - `PLAYLIST_ID_REGEX`: `^[A-Za-z0-9_-]{8,128}$`.

4. **Duration Parsing & JS `Math.round` Semantics**:
   - `parseDurationToMs` (`ytmusic-api.js` lines 251–278):
     - Numeric `duration`: returns `duration > 0 ? Math.round(duration * 1000) : 0`. (Negative or `NaN`/`Infinity` -> `0`; note JS `Math.round` rounds half toward `+∞`, e.g., `Math.round(-2.5) == -2`, though here `duration > 0`).
     - Object `{ seconds }`, `{ ms }`, `{ text }`: checked in exact order `seconds` -> `ms` -> `text` (`typeof === 'number' && Number.isFinite(...)`).
     - String: **strictly** `/^\d{1,2}(:\d{2}){1,2}$/` (`M:SS`, `MM:SS`, `H:MM:SS`, `HH:MM:SS`). Anything like `1:2:3:4`, `05`, `1,234:56`, or `120` returns `0`.
   - Note fallback order in `mapYtMusicTrack`: `raw.duration` || `raw.duration_seconds` || `raw.length_seconds` || `raw.length_text` || `flex_columns` runs || `fixed_columns` titles.

5. **Thumbnail Area Selection & Tie-Breaking**:
   - `pickBestThumbnail` (`ytmusic-api.js` lines 221–249):
     - Traverses `Array` -> `raw.contents` -> `raw.thumbnails` -> recursive `raw.thumbnail` -> `raw.content_image.image`.
     - Area formula: `w > 0 && h > 0 ? w * h : w || h || 0`.
     - Updates best only on strict `area > bestArea || !bestUrl` (preserves **first** element on equal area).
     - Note `youtubei.js` `Thumbnail.fromResponse` pre-sorts `thumbnails` by `b.width - a.width` descending; if implementing directly from raw JSON, either sort `b.width - a.width` or run `pickBestThumbnail` directly on the raw `thumbnails[]` array (strict `>` picks the largest-area thumbnail deterministically).
   - Fallback cover in `mapYtMusicTrack`: `https://i.ytimg.com/vi/${videoId}/hqdefault.jpg`.

6. **Track & Playlist Deduplication, Artist/Album Fallback, and Key Order**:
   - `dedupeById`: keeps first item seen for each `item.id` (preserves order).
   - `extractArtistsAndAlbum`: deduplicates artist names case-insensitively (`cleanName.toLowerCase()`), keeping first occurrence's `id` and casing. Ignores runs matching `isMetadataNoiseRun`. Falls back to `subtitle` / `flex_columns[1].title` split by `/\s*[•·]\s*/` and stops after pushing **1** (`break;`) non-noise segment (`ytmusic-api.js` lines 380–391).
   - `mapYtMusicPlaylistSummary` (`ytmusic-api.js` lines 501–507): only accepts items where `item_type === 'playlist'` OR `pageType === 'MUSIC_PAGE_TYPE_PLAYLIST'` OR `/^(VL|PL|RD|OLAK|UU|LL)/.test(playlistId)`. Note `url` strips leading `VL`: `https://music.youtube.com/playlist?list=${playlistId.replace(/^VL/, '')}`.
   - `IndexMap`: preserve exact property insertion order on `Track`, `PlaylistSummary`, `AlbumMeta`, `StreamResult`, and `LyricResult` structs/maps so JSON snapshots match `rust-anything` diffs cleanly.

7. **UTF-16 String Indexing & Slicing**:
   - Vietnamese titles/artists (`"Nơi Này Có Anh"`, `"Bế Em Qua Thềm"`, `"Sơn Tùng M-TP"`) are multi-byte in UTF-8 (`ơ`, `ề`, `ữ`) and BMP single code units in UTF-16, while emoji in YouTube video titles are surrogate pairs (`len = 2` in JS UTF-16 vs `4` bytes in Rust UTF-8). Never slice Rust `&str` by byte indices obtained from JS offsets; use `char` iteration or UTF-16 unit helpers (`src/utf16.rs` per `typescript.md` / `RULES.md`).

8. **Stream Cache, Singleflight, Probe & `yt-dlp` Hardening**:
   - `streamCache` TTL is `15 * 60 * 1000` ms (`900_000` ms); bypass with `skipCache: true` or `forceRefresh: true`.
   - `streamInflight` coalesces concurrent `getYtMusicSongUrl` calls for the same normalized `videoId` (note: both `"qHpE45b4INk"` and `"https://music.youtube.com/watch?v=qHpE45b4INk"` normalize to `"qHpE45b4INk"` before cache/inflight lookup!).
   - `probeStreamUrl` uses `GET` (not `HEAD`, because Google CDN `videoplayback` URLs often behave differently on `HEAD`) with `Range: bytes=0-`, `6s` timeout, requires status `200` or `206` and `bytesRead > 0` when a readable stream is present.
   - `resolveViaYtDlp` infers `mimeType`: `'audio/webm'` if `/[?&]mime=audio%2Fwebm/i` or `/mime=audio\/webm/i` matches `streamUrl`, else `'audio/mp4'`. `bitrate` is hardcoded `128000`, `duration` is `0`, `quality` is `'exhigh'`, `protocol` is `'http'`.
   - `ensureYtDlpBinary` checks `MINERADIO_YTDLP_CACHE_DIR` -> `MINERADIO_USER_DATA_DIR/bin` -> `(LOCALAPPDATA||APPDATA)/Mineradio/bin` -> `os.tmpdir()/mineradio-bin`, never executes shell strings (`Command::new` with discrete args), validates `>= 1 MiB` + magic bytes + `SHA2-256SUMS` (fail-closed unless `MINERADIO_YTDLP_ALLOW_UNVERIFIED=1`), and checks `.sha256` sidecar on cached binaries.
