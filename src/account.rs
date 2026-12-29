use windows::Data::Json::JsonObject;
use windows::Foundation::Uri;
use windows::Security::Credentials::{PasswordCredential, PasswordVault};
use windows::Security::Cryptography::Core::{HashAlgorithmNames, HashAlgorithmProvider};
use windows::Security::Cryptography::{BinaryStringEncoding, CryptographicBuffer};
use windows::Storage::Streams::{IBuffer, UnicodeEncoding};
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior};
use windows::Web::Http::{HttpClient, HttpMethod, HttpRequestMessage, HttpStringContent};
use windows::core::{HSTRING, h};

use crate::cast::NAME;

const FORM: &str = "application/x-www-form-urlencoded";

pub type Outcome<T> = Result<T, String>;

pub struct Account {
    pub name: &'static str,
    pub client_id: &'static str,
    pub token_url: &'static str,
}

impl Account {
    pub fn refresh(&self) -> Outcome<Option<String>> {
        let Some(saved) = self.saved() else {
            return Ok(None);
        };
        let form = format!("grant_type=refresh_token&refresh_token={saved}&client_id={}", self.client_id);
        match self.send(self.token_url, None, Some((&form, FORM)))? {
            (400 | 401, _) => Ok(None),
            answer => self.keep(&self.succeeded(answer)?).map(Some),
        }
    }

    pub fn exchange(&self, code: &str, verifier: &str, redirect: &str) -> Outcome<String> {
        let form = format!(
            "grant_type=authorization_code&code={code}&redirect_uri={redirect}&client_id={}&code_verifier={verifier}",
            self.client_id
        );
        self.keep(&self.succeeded(self.send(self.token_url, None, Some((&form, FORM)))?)?)
    }

    pub fn is_saved(&self) -> bool {
        self.saved().is_some()
    }

    fn saved(&self) -> Option<String> {
        let saved = PasswordVault::new().ok()?.Retrieve(&NAME.into(), &self.name.into()).ok()?;
        saved.RetrievePassword().ok()?;
        Some(saved.Password().ok()?.to_string())
    }

    fn keep(&self, body: &str) -> Outcome<String> {
        let answer = parse(body)?;
        if let Some(refresh) = text(&answer, "refresh_token") {
            PasswordCredential::CreatePasswordCredential(&NAME.into(), &self.name.into(), &refresh.into())
                .and_then(|sign_in| PasswordVault::new()?.Add(&sign_in))
                .map_err(|_| format!("Couldn't save the {} sign-in", self.name))?;
        }
        text(&answer, "access_token").ok_or_else(odd_answer)
    }

    pub fn get(&self, url: &str, token: &str) -> Outcome<String> {
        self.succeeded(self.send(url, Some(token), None)?)
    }

    pub fn post(&self, url: &str, token: &str, json: &str) -> Outcome<String> {
        self.succeeded(self.send(url, Some(token), Some((json, "application/json")))?)
    }

    fn succeeded(&self, (status, body): (i32, String)) -> Outcome<String> {
        match status {
            200..=299 => Ok(body),
            429 => Err(format!("{} is busy, try again in a bit", self.name)),
            _ => Err(format!("{} refused ({status})", self.name)),
        }
    }

    fn send(&self, url: &str, token: Option<&str>, content: Option<(&str, &str)>) -> Outcome<(i32, String)> {
        let run = || -> windows::core::Result<(i32, String)> {
            let method = if content.is_some() { HttpMethod::Post()? } else { HttpMethod::Get()? };
            let request = HttpRequestMessage::Create(&method, &Uri::CreateUri(&url.into())?)?;
            let headers = request.Headers()?;
            headers.TryAppendWithoutValidation(h!("User-Agent"), h!("Island/1.0"))?;
            if let Some(token) = token {
                headers.TryAppendWithoutValidation(h!("Authorization"), &format!("Bearer {token}").into())?;
            }
            if let Some((body, kind)) = content {
                request.SetContent(&HttpStringContent::CreateFromStringWithEncodingAndMediaType(
                    &body.into(),
                    UnicodeEncoding::Utf8,
                    &kind.into(),
                )?)?;
            }
            let filter = HttpBaseProtocolFilter::new()?;
            filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
            let response = HttpClient::Create(&filter)?.SendRequestAsync(&request)?.join()?;
            let body = response.Content()?.ReadAsStringAsync()?.join()?.to_string();
            Ok((response.StatusCode()?.0, body))
        };
        run().map_err(|_| format!("Couldn't reach {}", self.name))
    }
}

pub fn random_text() -> Outcome<String> {
    CryptographicBuffer::GenerateRandom(48).and_then(|bytes| url_text(&bytes)).map_err(|_| odd_answer())
}

pub fn challenge(verifier: &str) -> Outcome<String> {
    CryptographicBuffer::ConvertStringToBinary(&HSTRING::from(verifier), BinaryStringEncoding::Utf8)
        .and_then(|bytes| HashAlgorithmProvider::OpenAlgorithm(&HashAlgorithmNames::Sha256()?)?.HashData(&bytes))
        .and_then(|hash| url_text(&hash))
        .map_err(|_| odd_answer())
}

fn url_text(bytes: &IBuffer) -> windows::core::Result<String> {
    let text = CryptographicBuffer::EncodeToBase64String(bytes)?.to_string();
    Ok(text.trim_end_matches('=').replace('+', "-").replace('/', "_"))
}

pub fn parse(body: &str) -> Outcome<JsonObject> {
    JsonObject::Parse(&body.into()).map_err(|_| odd_answer())
}

pub fn text(object: &JsonObject, name: &str) -> Option<String> {
    object.GetNamedString(&name.into()).ok().map(|value| value.to_string())
}

pub fn odd_answer() -> String {
    "Got an unexpected answer".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_the_published_example() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(challenge(verifier).unwrap(), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!((43..=128).contains(&random_text().unwrap().len()));
    }

    #[test]
    fn missing_or_null_text_is_none() {
        let page = parse("{\"next\":null,\"name\":\"Rock\"}").unwrap();
        assert_eq!(text(&page, "next"), None);
        assert_eq!(text(&page, "id"), None);
        assert_eq!(text(&page, "name").as_deref(), Some("Rock"));
    }
}
