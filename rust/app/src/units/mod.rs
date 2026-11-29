//! Written by `rust-anything app lift`: every route is answered in Rust.

use std::collections::HashMap;

use axum::Router;
use axum::extract::Request;
use axum::response::Response;
use axum::routing::any;

mod audius_api;
mod cuefield;
mod deezer_api;
mod dj_analyzer;
mod jiosaavn_api;
mod nct_api;
mod providers_registry;
mod radiobrowser_api;
mod soundcloud_api;
mod spotify_api;
mod ytmusic_api;

pub fn router() -> Router {
    Router::new()
        .route("/api/album/detail", any(route_68))
        .route("/api/artist/detail", any(route_69))
        .route("/api/audius/charts", any(route_16))
        .route("/api/audius/playlist/tracks", any(route_17))
        .route("/api/audius/search", any(route_14))
        .route("/api/audius/song/url", any(route_15))
        .route("/api/beatmap/cache", any(route_59))
        .route("/api/beatmap/cache/status", any(route_58))
        .route("/api/cuefield/feedback", any(route_61))
        .route("/api/cuefield/transition", any(route_60))
        .route("/api/deezer/album/detail", any(route_4))
        .route("/api/deezer/charts", any(route_2))
        .route("/api/deezer/playlist/tracks", any(route_3))
        .route("/api/deezer/search", any(route_0))
        .route("/api/deezer/song/url", any(route_1))
        .route("/api/discover/home", any(route_70))
        .route("/api/jiosaavn/album/detail", any(route_28))
        .route("/api/jiosaavn/charts", any(route_26))
        .route("/api/jiosaavn/playlist/tracks", any(route_27))
        .route("/api/jiosaavn/search", any(route_24))
        .route("/api/jiosaavn/song/url", any(route_25))
        .route("/api/lyric", any(route_64))
        .route("/api/nct/charts", any(route_12))
        .route("/api/nct/lyric", any(route_11))
        .route("/api/nct/playlist/tracks", any(route_13))
        .route("/api/nct/search", any(route_9))
        .route("/api/nct/song/url", any(route_10))
        .route("/api/playlist/import", any(route_66))
        .route("/api/playlist/tracks", any(route_65))
        .route("/api/podcast/detail", any(route_55))
        .route("/api/podcast/dj-beatmap", any(route_57))
        .route("/api/podcast/hot", any(route_54))
        .route("/api/podcast/my/items", any(route_52))
        .route("/api/podcast/programs", any(route_56))
        .route("/api/podcast/search", any(route_53))
        .route("/api/radio/countries", any(route_7))
        .route("/api/radio/search", any(route_5))
        .route("/api/radio/song/url", any(route_8))
        .route("/api/radio/top", any(route_6))
        .route("/api/search", any(route_62))
        .route("/api/song/comments", any(route_67))
        .route("/api/song/url", any(route_63))
        .route("/api/soundcloud/charts", any(route_21))
        .route("/api/soundcloud/lyric", any(route_20))
        .route("/api/soundcloud/playlist/tracks", any(route_22))
        .route("/api/soundcloud/resolve", any(route_23))
        .route("/api/soundcloud/search", any(route_18))
        .route("/api/soundcloud/song/url", any(route_19))
        .route("/api/spotify/album/detail", any(route_42))
        .route("/api/spotify/album/like", any(route_37))
        .route("/api/spotify/album/like/check", any(route_36))
        .route("/api/spotify/config", any(route_31))
        .route("/api/spotify/logout", any(route_32))
        .route("/api/spotify/lyric", any(route_46))
        .route("/api/spotify/playlist/add-song", any(route_38))
        .route("/api/spotify/playlist/collect", any(route_40))
        .route("/api/spotify/playlist/create", any(route_39))
        .route("/api/spotify/playlist/tracks", any(route_41))
        .route("/api/spotify/recommendations", any(route_44))
        .route("/api/spotify/search", any(route_43))
        .route("/api/spotify/setup/diagnostics", any(route_30))
        .route("/api/spotify/song/like", any(route_35))
        .route("/api/spotify/song/like/check", any(route_34))
        .route("/api/spotify/song/url", any(route_45))
        .route("/api/spotify/status", any(route_29))
        .route("/api/spotify/user/playlists", any(route_33))
        .route("/api/weather/ip-location", any(route_72))
        .route("/api/weather/radio", any(route_71))
        .route("/api/ytmusic/home", any(route_50))
        .route("/api/ytmusic/lyric", any(route_49))
        .route("/api/ytmusic/playlist/tracks", any(route_51))
        .route("/api/ytmusic/search", any(route_47))
        .route("/api/ytmusic/song/url", any(route_48))
        .fallback(fallback)
}

async fn route_0(req: Request) -> Response {
    deezer_api::handle("/api/deezer/search", HashMap::new(), req).await
}

async fn route_1(req: Request) -> Response {
    deezer_api::handle("/api/deezer/song/url", HashMap::new(), req).await
}

async fn route_2(req: Request) -> Response {
    deezer_api::handle("/api/deezer/charts", HashMap::new(), req).await
}

async fn route_3(req: Request) -> Response {
    deezer_api::handle("/api/deezer/playlist/tracks", HashMap::new(), req).await
}

async fn route_4(req: Request) -> Response {
    deezer_api::handle("/api/deezer/album/detail", HashMap::new(), req).await
}

async fn route_5(req: Request) -> Response {
    radiobrowser_api::handle("/api/radio/search", HashMap::new(), req).await
}

async fn route_6(req: Request) -> Response {
    radiobrowser_api::handle("/api/radio/top", HashMap::new(), req).await
}

async fn route_7(req: Request) -> Response {
    radiobrowser_api::handle("/api/radio/countries", HashMap::new(), req).await
}

async fn route_8(req: Request) -> Response {
    radiobrowser_api::handle("/api/radio/song/url", HashMap::new(), req).await
}

async fn route_9(req: Request) -> Response {
    nct_api::handle("/api/nct/search", HashMap::new(), req).await
}

async fn route_10(req: Request) -> Response {
    nct_api::handle("/api/nct/song/url", HashMap::new(), req).await
}

async fn route_11(req: Request) -> Response {
    nct_api::handle("/api/nct/lyric", HashMap::new(), req).await
}

async fn route_12(req: Request) -> Response {
    nct_api::handle("/api/nct/charts", HashMap::new(), req).await
}

async fn route_13(req: Request) -> Response {
    nct_api::handle("/api/nct/playlist/tracks", HashMap::new(), req).await
}

async fn route_14(req: Request) -> Response {
    audius_api::handle("/api/audius/search", HashMap::new(), req).await
}

async fn route_15(req: Request) -> Response {
    audius_api::handle("/api/audius/song/url", HashMap::new(), req).await
}

async fn route_16(req: Request) -> Response {
    audius_api::handle("/api/audius/charts", HashMap::new(), req).await
}

async fn route_17(req: Request) -> Response {
    audius_api::handle("/api/audius/playlist/tracks", HashMap::new(), req).await
}

async fn route_18(req: Request) -> Response {
    soundcloud_api::handle("/api/soundcloud/search", HashMap::new(), req).await
}

async fn route_19(req: Request) -> Response {
    soundcloud_api::handle("/api/soundcloud/song/url", HashMap::new(), req).await
}

async fn route_20(req: Request) -> Response {
    soundcloud_api::handle("/api/soundcloud/lyric", HashMap::new(), req).await
}

async fn route_21(req: Request) -> Response {
    soundcloud_api::handle("/api/soundcloud/charts", HashMap::new(), req).await
}

async fn route_22(req: Request) -> Response {
    soundcloud_api::handle("/api/soundcloud/playlist/tracks", HashMap::new(), req).await
}

async fn route_23(req: Request) -> Response {
    soundcloud_api::handle("/api/soundcloud/resolve", HashMap::new(), req).await
}

async fn route_24(req: Request) -> Response {
    jiosaavn_api::handle("/api/jiosaavn/search", HashMap::new(), req).await
}

async fn route_25(req: Request) -> Response {
    jiosaavn_api::handle("/api/jiosaavn/song/url", HashMap::new(), req).await
}

async fn route_26(req: Request) -> Response {
    jiosaavn_api::handle("/api/jiosaavn/charts", HashMap::new(), req).await
}

async fn route_27(req: Request) -> Response {
    jiosaavn_api::handle("/api/jiosaavn/playlist/tracks", HashMap::new(), req).await
}

async fn route_28(req: Request) -> Response {
    jiosaavn_api::handle("/api/jiosaavn/album/detail", HashMap::new(), req).await
}

async fn route_29(req: Request) -> Response {
    spotify_api::handle("/api/spotify/status", HashMap::new(), req).await
}

async fn route_30(req: Request) -> Response {
    spotify_api::handle("/api/spotify/setup/diagnostics", HashMap::new(), req).await
}

async fn route_31(req: Request) -> Response {
    spotify_api::handle("/api/spotify/config", HashMap::new(), req).await
}

async fn route_32(req: Request) -> Response {
    spotify_api::handle("/api/spotify/logout", HashMap::new(), req).await
}

async fn route_33(req: Request) -> Response {
    spotify_api::handle("/api/spotify/user/playlists", HashMap::new(), req).await
}

async fn route_34(req: Request) -> Response {
    spotify_api::handle("/api/spotify/song/like/check", HashMap::new(), req).await
}

async fn route_35(req: Request) -> Response {
    spotify_api::handle("/api/spotify/song/like", HashMap::new(), req).await
}

async fn route_36(req: Request) -> Response {
    spotify_api::handle("/api/spotify/album/like/check", HashMap::new(), req).await
}

async fn route_37(req: Request) -> Response {
    spotify_api::handle("/api/spotify/album/like", HashMap::new(), req).await
}

async fn route_38(req: Request) -> Response {
    spotify_api::handle("/api/spotify/playlist/add-song", HashMap::new(), req).await
}

async fn route_39(req: Request) -> Response {
    spotify_api::handle("/api/spotify/playlist/create", HashMap::new(), req).await
}

async fn route_40(req: Request) -> Response {
    spotify_api::handle("/api/spotify/playlist/collect", HashMap::new(), req).await
}

async fn route_41(req: Request) -> Response {
    spotify_api::handle("/api/spotify/playlist/tracks", HashMap::new(), req).await
}

async fn route_42(req: Request) -> Response {
    spotify_api::handle("/api/spotify/album/detail", HashMap::new(), req).await
}

async fn route_43(req: Request) -> Response {
    spotify_api::handle("/api/spotify/search", HashMap::new(), req).await
}

async fn route_44(req: Request) -> Response {
    spotify_api::handle("/api/spotify/recommendations", HashMap::new(), req).await
}

async fn route_45(req: Request) -> Response {
    spotify_api::handle("/api/spotify/song/url", HashMap::new(), req).await
}

async fn route_46(req: Request) -> Response {
    spotify_api::handle("/api/spotify/lyric", HashMap::new(), req).await
}

async fn route_47(req: Request) -> Response {
    ytmusic_api::handle("/api/ytmusic/search", HashMap::new(), req).await
}

async fn route_48(req: Request) -> Response {
    ytmusic_api::handle("/api/ytmusic/song/url", HashMap::new(), req).await
}

async fn route_49(req: Request) -> Response {
    ytmusic_api::handle("/api/ytmusic/lyric", HashMap::new(), req).await
}

async fn route_50(req: Request) -> Response {
    ytmusic_api::handle("/api/ytmusic/home", HashMap::new(), req).await
}

async fn route_51(req: Request) -> Response {
    ytmusic_api::handle("/api/ytmusic/playlist/tracks", HashMap::new(), req).await
}

async fn route_52(req: Request) -> Response {
    ytmusic_api::handle("/api/podcast/my/items", HashMap::new(), req).await
}

async fn route_53(req: Request) -> Response {
    ytmusic_api::handle("/api/podcast/search", HashMap::new(), req).await
}

async fn route_54(req: Request) -> Response {
    ytmusic_api::handle("/api/podcast/hot", HashMap::new(), req).await
}

async fn route_55(req: Request) -> Response {
    ytmusic_api::handle("/api/podcast/detail", HashMap::new(), req).await
}

async fn route_56(req: Request) -> Response {
    ytmusic_api::handle("/api/podcast/programs", HashMap::new(), req).await
}

async fn route_57(req: Request) -> Response {
    dj_analyzer::handle("/api/podcast/dj-beatmap", HashMap::new(), req).await
}

async fn route_58(req: Request) -> Response {
    cuefield::handle("/api/beatmap/cache/status", HashMap::new(), req).await
}

async fn route_59(req: Request) -> Response {
    cuefield::handle("/api/beatmap/cache", HashMap::new(), req).await
}

async fn route_60(req: Request) -> Response {
    cuefield::handle("/api/cuefield/transition", HashMap::new(), req).await
}

async fn route_61(req: Request) -> Response {
    cuefield::handle("/api/cuefield/feedback", HashMap::new(), req).await
}

async fn route_62(req: Request) -> Response {
    providers_registry::handle("/api/search", HashMap::new(), req).await
}

async fn route_63(req: Request) -> Response {
    providers_registry::handle("/api/song/url", HashMap::new(), req).await
}

async fn route_64(req: Request) -> Response {
    providers_registry::handle("/api/lyric", HashMap::new(), req).await
}

async fn route_65(req: Request) -> Response {
    providers_registry::handle("/api/playlist/tracks", HashMap::new(), req).await
}

async fn route_66(req: Request) -> Response {
    providers_registry::handle("/api/playlist/import", HashMap::new(), req).await
}

async fn route_67(req: Request) -> Response {
    providers_registry::handle("/api/song/comments", HashMap::new(), req).await
}

async fn route_68(req: Request) -> Response {
    providers_registry::handle("/api/album/detail", HashMap::new(), req).await
}

async fn route_69(req: Request) -> Response {
    providers_registry::handle("/api/artist/detail", HashMap::new(), req).await
}

async fn route_70(req: Request) -> Response {
    providers_registry::handle("/api/discover/home", HashMap::new(), req).await
}

async fn route_71(req: Request) -> Response {
    providers_registry::handle("/api/weather/radio", HashMap::new(), req).await
}

async fn route_72(req: Request) -> Response {
    providers_registry::handle("/api/weather/ip-location", HashMap::new(), req).await
}

async fn fallback(req: Request) -> Response {
    providers_registry::handle("*", HashMap::new(), req).await
}
