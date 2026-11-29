# Port map: Mineradio

12 of 40 units have a Rust port; no original changed since it was recorded.

## Ports

| Unit | Crate | In Rust | Kept in the original | Cases | Last diff | Original |
| --- | --- | --- | --- | ---: | ---: | --- |
| `audius-api.js` | `rust/audius-api-rs` | `searchAudius`, `getAudiusCharts`, `getAudiusPlaylist`, `getAudiusSongUrl`, `mapAudiusTrack` | - | 16 | 16/16 | unchanged |
| `cuefield/` | `rust/cuefield-rs` | `normalizeMineradioBeatMap`, `evaluateCadenceBoundary`, `chooseEndCrossfadeDuration`, `planBridge`, `trustedClimax`, `buildCueProfile`, `toNumber`, `round`, `appendCuefieldFeedback`, `buildCuefieldFeedbackRecord`, `compactPair`, `compactLocalMusical`, `compactString`, `compactVersion`, `feedbackCohort`, `readCuefieldFeedbackStats`, `sanitizeShadowDiagnostics`, `compactTransition`, `findHookEntry`, `findOutgoingPhrase`, `findSectionEntries`, `findSectionEntry`, `normalizeText`, `parseLrc`, `scoreLyricLink`, `buildLiveTailEvidence`, `planCuefieldTransitionFromCache`, `buildMusicalProfile`, `compareMusicalProfiles`, `compareLocalMusicalWindows`, `distanceToWindow`, `estimateKey`, `keyCompatibility`, `nearestReliableWindow`, `fallbackListenFloor`, `overlapContractFor`, `resolveListeningFloor`, `scoreOverlapContract`, `buildSafetyTimelineForAnchors`, `measureTimelineWindow`, `planRecipeCandidates`, `analyzeSectionCandidates`, `chooseTransitionCandidates`, `scoreExit`, `scoreEntry`, `scoreCandidatePair`, `buildShadowDiagnostics`, `buildStructureMap`, `buildTransitionArtifact`, `computeTransitionArtifactId`, `verifyTransitionArtifact`, `evaluateTransitionPair`, `inferStyleCompatibility`, `isClosedOutgoingPhrase`, `classifyTransitionRoute`, `chooseTransitionWindow`, `isAnchoredLandingDiagnosticValid`, `buildCuefieldVersion`, `cuefieldSourceFiles` | - | 1684 | 1684/1684 | unchanged |
| `deezer-api.js` | `rust/deezer-api-rs` | `searchDeezer`, `getDeezerCharts`, `getDeezerPlaylist`, `getDeezerAlbum`, `getDeezerTrack`, `getDeezerSongUrl`, `mapDeezerTrack` | - | 26 | 26/26 | unchanged |
| `dj-analyzer.js` | `rust/dj-analyzer-rs` | `analyzePodcastDjStream`, `analyzePodcastDjIntro`, `analyzePodcastDjRangeSamples`, `buildBeatMapFromLowEnergy` | `decodePodcastDjEnergyRange` | 203 | 203/203 | unchanged |
| `jiosaavn-api.js` | `rust/jiosaavn-api-rs` | `searchJioSaavn`, `getJioSaavnCharts`, `getJioSaavnPlaylist`, `getJioSaavnAlbum`, `getJioSaavnSongUrl`, `mapJioSaavnTrack`, `decodeHtmlEntities`, `decryptJioSaavnUrl`, `upgradeMediaPreviewUrl` | - | 38 | 38/38 | unchanged |
| `lrclib-api.js` | `rust/lrclib-api-rs` | `cleanTrackTitleForLyrics`, `cleanArtistNameForLyrics`, `fetchLrclibLyrics`, `scoreLrclibCandidate`, `clearLrclibCache` | - | 36 | 36/36 | unchanged |
| `nct-api.js` | `rust/nct-api-rs` | `searchNct`, `getNctSongUrl`, `decryptNctLrcHex`, `cleanNctLrcText`, `getNctLyric`, `getNctCharts`, `getNctChartDetail`, `getNctTop100`, `getNctPlaylist`, `extractNctPlaylistKey`, `mapNctSong` | - | 39 | 39/39 | unchanged |
| `providers-registry.js` | `rust/providers-registry-rs` | `loadProviderModule`, `searchProviderTracks`, `fetchProviderSongUrl`, `normalizeTrack`, `scoreTrackMatch`, `resolvePlayableFallback`, `resolveDeezerSongUrl`, `resolveUnifiedLyrics`, `importPublicPlaylistUrl`, `detectPlaylistProvider` | - | 74 | 74/74 | unchanged |
| `radiobrowser-api.js` | `rust/radiobrowser-api-rs` | `searchRadioStations`, `getTopRadioStations`, `getRadioCountries`, `getRadioStationUrl`, `mapRadioStation` | - | 20 | 20/20 | unchanged |
| `soundcloud-api.js` | `rust/soundcloud-api-rs` | `getSoundCloudClientId`, `upscaleArtwork`, `isSnippedOnly`, `mapSoundCloudTrack`, `searchSoundCloud`, `getSoundCloudCharts`, `resolveSoundCloudUrl`, `getSoundCloudSongUrl`, `getSoundCloudPlaylist` | - | 28 | 28/28 | unchanged |
| `spotify-api.js` | `rust/spotify-api-rs` | `getSpotifyConfig`, `getSpotifyOAuthConfig`, `saveSpotifyConfig`, `buildSpotifyOAuthAuthorizeUrl`, `exchangeSpotifyOAuthCode`, `saveSpotifyOAuthToken`, `clearSpotifyToken`, `handleSpotifyStatus`, `handleSpotifySetupDiagnostics`, `handleSpotifySearch`, `handleSpotifyRecommendations`, `handleSpotifyUserPlaylists`, `handleSpotifyPlaylistTracks`, `handleSpotifyAlbumDetail`, `handleSpotifyLibraryCheck`, `handleSpotifyLibrarySet`, `handleSpotifyPlaylistAddSong`, `handleSpotifyCreatePlaylist`, `handleSpotifySongUrl`, `handleSpotifyLyric` | - | 34 | 34/34 | unchanged |
| `ytmusic-api.js` | `rust/ytmusic-api-rs` | `extractVideoId`, `extractPlaylistId`, `extractAlbumId`, `mapYtMusicTrack`, `searchYtMusic`, `getYtMusicHome`, `getYtMusicSongUrl`, `getYtMusicLyric`, `getYtMusicPlaylist`, `getYtMusicAlbum`, `searchYtMusicPodcasts`, `getYtMusicHotPodcasts`, `resolveYtDlpBinary`, `ensureYtDlpBinary` | - | 931 | 931/931 | unchanged |

## Whole app

| Glue | Runs |
| --- | --- |
| `rust/app/src/units/audius_api.rs` | Rust only |
| `rust/app/src/units/cuefield.rs` | Rust only |
| `rust/app/src/units/deezer_api.rs` | Rust only |
| `rust/app/src/units/dj_analyzer.rs` | Rust only |
| `rust/app/src/units/jiosaavn_api.rs` | Rust only |
| `rust/app/src/units/nct_api.rs` | Rust only |
| `rust/app/src/units/providers_registry.rs` | Rust only |
| `rust/app/src/units/radiobrowser_api.rs` | Rust only |
| `rust/app/src/units/soundcloud_api.rs` | Rust only |
| `rust/app/src/units/spotify_api.rs` | Rust only |
| `rust/app/src/units/ytmusic_api.rs` | Rust only |

## Not ported yet

In the order `analyze` suggests.

| Unit | Status | Lines | Exports | Readiness |
| --- | --- | ---: | ---: | ---: |
| `chunk_1060.js` | ready | 1 | 0 | 98 |
| `chunk_4435.js` | ready | 1 | 0 | 86 |
| `webpack.js` | ready | 1 | 0 | 82 |
| `contest_slug.js` | ready | 1 | 0 | 81 |
| `chunk_5344.js` | ready | 1 | 0 | 78 |
| `public/js/` | ready | 162 | 0 | 87 |
| `parse_webpack.js` | ready | 4 | 0 | 100 |
| `read_1060.js` | ready | 3 | 0 | 100 |
| `read_4435.js` | ready | 3 | 0 | 100 |
| `uet-contest-extension/` | ready | 623 | 0 | 60 |
| `chunk_9091.js` | caution | 3 | 0 | 14 |
| `public/js/modules/` | caution | 1666 | 0 | 48 |
| `public/vendor/sonic-workshop/assets/` | caution | 4235 | 0 | 0 |
| `public/` | caution | 1785 | 0 | 37 |
| `public/vendor/` | caution | 3 | 0 | 0 |
| `public/js/modules/01-scene/` | caution | 2277 | 0 | 27 |
| `public/js/modules/08-account/` | caution | 1676 | 0 | 22 |
| `public/js/modules/05-playback/` | caution | 12797 | 0 | 0 |
| `server.js` | caution | 4244 | 0 | 0 |
| `desktop/` | blocked | 16010 | 0 | 0 |
| `public/js/modules/03-beat/` | caution | 3525 | 0 | 0 |
| `public/js/modules/02-visual/` | caution | 11691 | 0 | 0 |
| `scripts/` | blocked | 12174 | 0 | 0 |
| `public/js/modules/04-shelf/` | caution | 2594 | 0 | 0 |
| `public/js/modules/06-lyrics/` | caution | 3876 | 0 | 0 |
| `public/js/modules/07-fx/` | caution | 8448 | 0 | 0 |
| `public/js/modules/10-shell/` | caution | 3577 | 0 | 0 |
| `public/js/modules/00-state/` | caution | 3161 | 0 | 0 |

2 of these units have no port on purpose (2 blocked, 0 kept in the original), so 26 units are left to port:

- `desktop/`: blocked, Uses dynamic code (eval, new Function or computed imports)
- `scripts/`: blocked, Uses dynamic code (eval, new Function or computed imports)

Regenerate with `rust-anything map --write`. Commit this file: when the original changes upstream, the next map marks every port whose recording it outdated.
