mod db;
mod errors;
mod game;
mod groupthem;
mod models;
mod token;
mod wordguess;

use actix_web::{
    cookie::{Cookie, SameSite},
    web, App, HttpRequest, HttpResponse, HttpServer,
};
use errors::ApiError;
use models::{GroupThemRequest, UserGameState, WordGuessRequest};

use crate::{db::DbPool, game::Game as _};

const COOKIE_STALE: &str = "stale_token";
const COOKIE_FRESH: &str = "fresh_token";

fn build_cookie(name: &str, value: String) -> Cookie<'static> {
    Cookie::build(name.to_owned(), value)
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(false)
        .finish()
}

fn read_tokens(req: &HttpRequest) -> Option<(String, String)> {
    let stale = req.cookie(COOKIE_STALE)?.value().to_string();
    let fresh = req.cookie(COOKIE_FRESH)?.value().to_string();
    Some((stale, fresh))
}

async fn get_or_create_user(
    pool: web::Data<DbPool>,
    req: &HttpRequest,
) -> Result<(UserGameState, String, String, Option<(Cookie<'static>, Cookie<'static>)>), ApiError> {
    let tokens = read_tokens(req);
    let pool2 = pool.clone();

    web::block(move || {
        let conn = pool2.get().map_err(|e| ApiError::Internal(e.to_string()))?;

        match tokens {
            Some((stale, fresh)) => {
                let u = db::get_user_by_tokens(&conn, &stale, &fresh)?;
                Ok((u.game_state, u.stale_token, u.fresh_token, None))
            }
            None => {
                let u = db::create_user(&conn)?;
                let c1 = build_cookie(COOKIE_STALE, u.stale_token.clone());
                let c2 = build_cookie(COOKIE_FRESH, u.fresh_token.clone());
                Ok((u.game_state, u.stale_token, u.fresh_token, Some((c1, c2))))
            }
        }
    })
    .await
    .map_err(|e| ApiError::Internal(format!("DB worker error: {e}")))?
}

fn apply_cookies(
    mut resp: HttpResponse,
    created: Option<(Cookie<'static>, Cookie<'static>)>,
    rotated: Option<(String, String)>,
) -> HttpResponse {
    if let Some((stale, fresh)) = rotated {
        let _ = resp.add_cookie(&build_cookie(COOKIE_STALE, stale));
        let _ = resp.add_cookie(&build_cookie(COOKIE_FRESH, fresh));
    } else if let Some((c1, c2)) = created {
        let _ = resp.add_cookie(&c1);
        let _ = resp.add_cookie(&c2);
    }
    resp
}

async fn wordguess_get_state(
    pool: web::Data<DbPool>,
    req: HttpRequest,
) -> Result<HttpResponse, ApiError> {
    let (state, _stale, _fresh, created) = get_or_create_user(pool, &req).await?;
    let public = state.word_guess.public();

    let resp = HttpResponse::Ok().json(public);
    Ok(apply_cookies(resp, created, None))
}

async fn wordguess_game(
    pool: web::Data<DbPool>,
    req: HttpRequest,
    payload: web::Json<WordGuessRequest>,
) -> Result<HttpResponse, ApiError> {
    let (mut state, stale, fresh, created) = get_or_create_user(pool.clone(), &req).await?;

    let new_wordguess = state.word_guess.guess(payload.guess.as_str())?;
    state.word_guess = new_wordguess;

    let pool2 = pool.clone();
    let stale2 = stale.clone();
    let fresh2 = fresh.clone();
    let state_for_db = state.clone();

    let new_fresh = web::block(move || {
        let mut conn = pool2.get().map_err(|e| ApiError::Internal(e.to_string()))?;
        db::update_user_game_state(&mut *conn, &stale2, &fresh2, &state_for_db)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::Internal(format!("DB worker error: {e}")))??;

    let body = serde_json::json!({ "game_state": state.word_guess.public() });
    let resp = HttpResponse::Ok().json(body);

    Ok(apply_cookies(resp, created, Some((stale, new_fresh))))
}

async fn groupthem_get_state(
    pool: web::Data<DbPool>,
    req: HttpRequest,
) -> Result<HttpResponse, ApiError> {
    let (mut state, _stale, _fresh, created) = get_or_create_user(pool.clone(), &req).await?;

    let words = groupthem::get_words_cached(pool.clone(), 0).await?;

    state.group_them.ensure_words(&words);

    let resp = HttpResponse::Ok().json(&state.group_them);
    Ok(apply_cookies(resp, created, None))
}

async fn groupthem_game(
    pool: web::Data<DbPool>,
    req: HttpRequest,
    payload: web::Json<GroupThemRequest>,
) -> Result<HttpResponse, ApiError> {
    let (mut state, stale, fresh, created) = get_or_create_user(pool.clone(), &req).await?;

    let words = groupthem::get_words_cached(pool.clone(), 0).await?;
    state.group_them.ensure_words(&words);

    let new_group = state.group_them.guess(payload.guess.clone())?;
    state.group_them = new_group;

    let pool2 = pool.clone();
    let stale2 = stale.clone();
    let fresh2 = fresh.clone();
    let state_for_db = state.clone();

    let new_fresh = web::block(move || {
        let mut conn = pool2.get().map_err(|e| ApiError::Internal(e.to_string()))?;
        db::update_user_game_state(&mut *conn, &stale2, &fresh2, &state_for_db)
            .map_err(ApiError::from)
    })
    .await
    .map_err(|e| ApiError::Internal(format!("DB worker error: {e}")))??;

    let resp = HttpResponse::Ok().json(serde_json::json!({ "game_state": state.group_them }));
    Ok(apply_cookies(resp, created, Some((stale, new_fresh))))
}

async fn get_schema(path: web::Path<String>) -> Result<HttpResponse, ApiError> {
    match path.to_lowercase().as_str() {
        "wordguess" => Ok(HttpResponse::Ok().body(models::WordGuessRequest::schema()?)),
        "groupthem" => Ok(HttpResponse::Ok().body(models::GroupThemRequest::schema()?)),
        _ => Err(ApiError::NotFound("schema not found".to_string())),
    }
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let pool = db::init_pool("database.sqlite");

    HttpServer::new(move || {
        let json_cfg = web::JsonConfig::default()
            .limit(16 * 1024)
            .error_handler(|err, _req| ApiError::from(err).into());

        App::new()
            .app_data(web::Data::new(pool.clone()))
            .app_data(json_cfg)
            .service(
                web::resource("/wordguess")
                    .route(web::get().to(wordguess_get_state))
                    .route(web::post().to(wordguess_game)),
            )
            .service(
                web::resource("/groupthem")
                    .route(web::get().to(groupthem_get_state))
                    .route(web::post().to(groupthem_game)),
            )
            .service(web::resource("/{segment}/schema").route(web::get().to(get_schema)))
    })
    .bind(("127.0.0.1", 8080))?
    .shutdown_timeout(10)
    .run()
    .await
}
