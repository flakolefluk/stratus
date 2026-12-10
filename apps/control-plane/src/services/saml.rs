//! SAML 2.0 service-provider login.
//!
//! `saml-rs` verifies the signed assertion (via the pure-Rust bergshamra XML
//! security stack), issuer, audience, subject confirmation, time window, and
//! the `InResponseTo` correlation with the request we sent. The IdP metadata
//! comes from an inline value, a mounted file, or a URL:
//!
//! - `STRATUS_SAML_IDP_ENTITY_ID`
//! - `STRATUS_SAML_IDP_METADATA`, `_FILE`, or `_URL`
//! - `STRATUS_SAML_SP_ENTITY_ID` (default `{APP_URL}/auth/saml/metadata`)
//! - `STRATUS_SAML_ACS_URL` (default `{APP_URL}/auth/saml/acs`)
//! - `STRATUS_SAML_LABEL` (login button label, default `SAML`)
//! - `STRATUS_SAML_ORGANIZATION`, `STRATUS_SAML_DEFAULT_ROLE`
//! - `STRATUS_SAML_GROUPS_ATTRIBUTE` (default `groups`)

use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use saml_rs::{
    AcsEndpoint, AssertionSignaturePolicy, AuthnRequest, BrowserInput, CertificatePem, Credentials, EntityId,
    FormField, IdpDescriptor, InMemoryReplayCache, LogoutBinding, LogoutRequest, LogoutResponse, LogoutSubject,
    MetadataTrustPolicy, NameId, Pending, PendingSnapshot, PrivateKeyPem, RelayStateParam, ReplayPolicy, RespondSlo,
    Saml, SamlValidationContext, SessionIndex, SloEndpoint, Sp, SpConfig, SpValidationPolicy, SsoResponse, SsoSession,
    StartSlo, StartSso,
};

#[derive(Clone)]
pub struct Config {
    pub idp_entity_id: String,
    pub idp_metadata: Option<String>,
    pub idp_metadata_file: Option<String>,
    pub idp_metadata_url: Option<String>,
    pub sp_entity_id: String,
    pub acs_url: String,
    pub slo_url: String,
    pub sp_key: Option<String>,
    pub sp_cert: Option<String>,
    pub label: String,
    pub organization: Option<String>,
    pub default_role: String,
    pub groups_attribute: String,
}

fn value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn material(inline: &str, file: &str) -> Option<String> {
    value(inline).or_else(|| value(file).and_then(|path| std::fs::read_to_string(path).ok()))
}

pub fn config() -> Option<Config> {
    let idp_entity_id = value("STRATUS_SAML_IDP_ENTITY_ID")?;
    let idp_metadata = value("STRATUS_SAML_IDP_METADATA");
    let idp_metadata_file = value("STRATUS_SAML_IDP_METADATA_FILE");
    let idp_metadata_url = value("STRATUS_SAML_IDP_METADATA_URL");
    if idp_metadata.is_none() && idp_metadata_file.is_none() && idp_metadata_url.is_none() {
        return None;
    }

    let app_url = std::env::var("APP_URL")
        .unwrap_or_else(|_| "http://localhost:8000".to_string())
        .trim_end_matches('/')
        .to_string();

    Some(Config {
        idp_entity_id,
        idp_metadata,
        idp_metadata_file,
        idp_metadata_url,
        sp_entity_id: value("STRATUS_SAML_SP_ENTITY_ID").unwrap_or_else(|| format!("{app_url}/auth/saml/metadata")),
        acs_url: value("STRATUS_SAML_ACS_URL").unwrap_or_else(|| format!("{app_url}/auth/saml/acs")),
        slo_url: value("STRATUS_SAML_SLO_URL").unwrap_or_else(|| format!("{app_url}/auth/saml/slo")),
        sp_key: material("STRATUS_SAML_SP_KEY", "STRATUS_SAML_SP_KEY_FILE"),
        sp_cert: material("STRATUS_SAML_SP_CERT", "STRATUS_SAML_SP_CERT_FILE"),
        label: value("STRATUS_SAML_LABEL").unwrap_or_else(|| "SAML".to_string()),
        organization: value("STRATUS_SAML_ORGANIZATION"),
        default_role: value("STRATUS_SAML_DEFAULT_ROLE").unwrap_or_else(|| "member".to_string()),
        groups_attribute: value("STRATUS_SAML_GROUPS_ATTRIBUTE").unwrap_or_else(|| "groups".to_string()),
    })
}

fn sp(config: &Config) -> Result<Saml<Sp>, String> {
    let entity_id = EntityId::try_new(config.sp_entity_id.clone()).map_err(|error| error.to_string())?;
    let acs = AcsEndpoint::post(config.acs_url.clone()).map_err(|error| error.to_string())?;
    let validation = SpValidationPolicy {
        assertions: AssertionSignaturePolicy::RequireSigned,
        ..SpValidationPolicy::recommended()
    };
    let slo = SloEndpoint::post(config.slo_url.clone()).map_err(|error| error.to_string())?;
    let mut builder = SpConfig::builder(entity_id)
        .acs_endpoint(acs)
        .slo_endpoint(slo)
        .validation(validation);
    if let (Some(key), Some(cert)) = (&config.sp_key, &config.sp_cert) {
        builder = builder.credentials(Credentials {
            signing_key: Some(PrivateKeyPem::new(key)),
            signing_certificate: Some(CertificatePem::new(cert)),
            ..Credentials::default()
        });
    }

    Saml::sp(builder.build().map_err(|error| error.to_string())?).map_err(|error| error.to_string())
}

async fn idp_metadata(config: &Config) -> Result<String, String> {
    if let Some(xml) = &config.idp_metadata {
        return Ok(xml.clone());
    }
    if let Some(path) = &config.idp_metadata_file {
        return std::fs::read_to_string(path).map_err(|error| error.to_string());
    }
    if let Some(url) = &config.idp_metadata_url {
        let response = reqwest::Client::new()
            .get(url)
            .header("accept", "application/xml")
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .map_err(|error| error.to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("IdP metadata request failed ({status})"));
        }
        return response.text().await.map_err(|error| error.to_string());
    }

    Err("no IdP metadata is configured".to_string())
}

async fn descriptor(config: &Config) -> Result<(Saml<Sp>, IdpDescriptor), String> {
    let sp = sp(config)?;
    let xml = idp_metadata(config).await?;
    let entity_id = EntityId::try_new(config.idp_entity_id.clone()).map_err(|error| error.to_string())?;
    let idp = IdpDescriptor::from_metadata_xml_for(entity_id, &xml, MetadataTrustPolicy::UnsignedForCompatibility)
        .map_err(|error| error.to_string())?;
    Ok((sp, idp))
}

/// SP metadata XML for the IdP to import.
pub fn metadata(config: &Config) -> Result<String, String> {
    sp(config).map(|sp| sp.metadata_xml().to_string())
}

pub struct Started {
    pub redirect_url: Option<String>,
    pub form_action: Option<String>,
    pub form_fields: Vec<(String, String)>,
    pub request_id: String,
}

/// Start a login with HTTP-Redirect when the IdP publishes it, otherwise an
/// auto-submitting HTTP-POST form.
pub async fn start(config: &Config) -> Result<Started, String> {
    let (sp, idp) = descriptor(config).await?;

    if let Ok(started) = sp.start_sso(&idp, StartSso::redirect())
        && let Ok(url) = started.outbound.redirect_url()
    {
        return Ok(Started {
            redirect_url: Some(url.to_string()),
            form_action: None,
            form_fields: Vec::new(),
            request_id: started.pending.request_id().as_str().to_string(),
        });
    }

    let started = sp
        .start_sso(&idp, StartSso::post())
        .map_err(|error| error.to_string())?;
    let form = started.outbound.post_form().map_err(|error| error.to_string())?;
    Ok(Started {
        redirect_url: None,
        form_action: Some(form.action().as_str().to_string()),
        form_fields: form
            .fields()
            .iter()
            .map(|field| (field.name().to_string(), field.value().to_string()))
            .collect(),
        request_id: started.pending.request_id().as_str().to_string(),
    })
}

static REPLAY_CACHE: OnceLock<Mutex<InMemoryReplayCache>> = OnceLock::new();

fn replay_cache() -> std::sync::MutexGuard<'static, InMemoryReplayCache> {
    REPLAY_CACHE
        .get_or_init(|| Mutex::new(InMemoryReplayCache::new().with_max_entries(10_000)))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Verify an ACS POST, fetching URL metadata when configured.
pub async fn finish_async(
    config: &Config,
    fields: Vec<(String, String)>,
    request_id: &str,
) -> Result<SsoSession, String> {
    let (sp, idp) = descriptor(config).await?;
    let snapshot = PendingSnapshot::<AuthnRequest>::authn_request(
        request_id,
        RelayStateParam::absent(),
        config.idp_entity_id.clone(),
        "post",
        config.acs_url.clone(),
        "post",
    );
    let pending = Pending::<AuthnRequest>::from_snapshot(snapshot).map_err(|error| error.to_string())?;
    let fields = fields
        .into_iter()
        .map(|(name, value)| FormField::new(name, value))
        .collect::<Vec<_>>();
    let mut cache = replay_cache();
    let validation = SamlValidationContext::new(SystemTime::now(), ReplayPolicy::RequireCache(&mut *cache));

    sp.finish_sso(&idp, &pending, BrowserInput::<SsoResponse>::post(fields), validation)
        .map_err(|error| error.to_string())
}

pub struct StartedLogout {
    pub redirect_url: Option<String>,
    pub form_action: Option<String>,
    pub form_fields: Vec<(String, String)>,
    pub request_id: String,
}

/// Start SP-initiated logout (HTTP-Redirect or POST).
pub async fn start_logout(
    config: &Config,
    name_id: &str,
    session_index: Option<String>,
) -> Result<StartedLogout, String> {
    let (sp, idp) = descriptor(config).await?;
    let session_indexes = session_index
        .and_then(|value| SessionIndex::try_new(value).ok())
        .into_iter()
        .collect();
    let subject = LogoutSubject::new(NameId::new(name_id, None), session_indexes);

    if let Ok(started) = sp.start_slo(&idp, subject.clone(), StartSlo::redirect())
        && let Ok(url) = started.outbound.redirect_url()
    {
        return Ok(StartedLogout {
            redirect_url: Some(url.to_string()),
            form_action: None,
            form_fields: Vec::new(),
            request_id: started.pending.id().as_str().to_string(),
        });
    }

    let started = sp
        .start_slo(&idp, subject, StartSlo::post())
        .map_err(|error| error.to_string())?;
    let form = started.outbound.post_form().map_err(|error| error.to_string())?;
    Ok(StartedLogout {
        redirect_url: None,
        form_action: Some(form.action().as_str().to_string()),
        form_fields: form
            .fields()
            .iter()
            .map(|field| (field.name().to_string(), field.value().to_string()))
            .collect(),
        request_id: started.pending.id().as_str().to_string(),
    })
}

/// Finish SP-initiated logout after the IdP returns a LogoutResponse.
pub async fn finish_logout_response(
    config: &Config,
    fields: Vec<(String, String)>,
    request_id: &str,
) -> Result<(), String> {
    let (sp, idp) = descriptor(config).await?;
    let snapshot = PendingSnapshot::<LogoutRequest>::logout_request(
        request_id,
        RelayStateParam::absent(),
        config.idp_entity_id.clone(),
        LogoutBinding::Post,
    );
    let pending = Pending::<LogoutRequest>::from_snapshot(snapshot).map_err(|error| error.to_string())?;
    let fields = fields
        .into_iter()
        .map(|(name, value)| FormField::new(name, value))
        .collect::<Vec<_>>();
    // LogoutResponse validation is idempotent and the response has no
    // NotOnOrAfter to derive a replay deadline from; the pending request id
    // already correlates it.
    let validation = SamlValidationContext::new(SystemTime::now(), ReplayPolicy::DisabledForCompatibility);
    sp.finish_slo(&idp, &pending, BrowserInput::<LogoutResponse>::post(fields), validation)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Respond to an IdP-initiated LogoutRequest. Returns a redirect URL or a POST
/// form to send the LogoutResponse back to the IdP.
pub async fn respond_logout(
    config: &Config,
    fields: Vec<(String, String)>,
) -> Result<(Option<String>, String, Vec<(String, String)>), String> {
    let (sp, idp) = descriptor(config).await?;
    let fields = fields
        .into_iter()
        .map(|(name, value)| FormField::new(name, value))
        .collect::<Vec<_>>();
    let mut cache = replay_cache();
    let validation = SamlValidationContext::new(SystemTime::now(), ReplayPolicy::RequireCache(&mut *cache));
    let request = sp
        .receive_slo(&idp, BrowserInput::<LogoutRequest>::post(fields), validation)
        .map_err(|error| error.to_string())?;
    let response = sp
        .respond_slo(&idp, &request, RespondSlo::post())
        .map_err(|error| error.to_string())?;
    if let Ok(url) = response.redirect_url() {
        return Ok((Some(url.to_string()), String::new(), Vec::new()));
    }
    let form = response.post_form().map_err(|error| error.to_string())?;
    Ok((
        None,
        form.action().as_str().to_string(),
        form.fields()
            .iter()
            .map(|field| (field.name().to_string(), field.value().to_string()))
            .collect(),
    ))
}

/// Whether unsolicited (IdP-initiated) responses are accepted.
pub fn allow_idp_initiated() -> bool {
    std::env::var("STRATUS_SAML_ALLOW_IDP_INITIATED")
        .ok()
        .map(|value| value.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Accept an IdP-initiated response (no AuthnRequest correlation).
pub async fn finish_unsolicited_async(config: &Config, fields: Vec<(String, String)>) -> Result<SsoSession, String> {
    let (sp, idp) = descriptor(config).await?;
    let fields = fields
        .into_iter()
        .map(|(name, value)| FormField::new(name, value))
        .collect::<Vec<_>>();
    let mut cache = replay_cache();
    let validation = SamlValidationContext::new(SystemTime::now(), ReplayPolicy::RequireCache(&mut *cache));
    sp.accept_unsolicited_sso(&idp, BrowserInput::<SsoResponse>::post(fields), validation)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        Config, finish_async, finish_logout_response, finish_unsolicited_async, respond_logout, sp, start, start_logout,
    };
    use saml_rs::{
        Attribute, AttributeValue, Attributes, AuthnRequest, BrowserInput, CertificatePem, Credentials, EntityId,
        FormField, IdpConfig, IdpValidationPolicy, LogoutRequest, LogoutSubject, MetadataTrustPolicy, NameId,
        PrivateKeyPem, ReplayPolicy, RespondSlo, RespondSso, Saml, SamlValidationContext, SloEndpoint, SpDescriptor,
        SsoEndpoint, StartSlo, Subject,
    };
    use std::time::SystemTime;

    const IDP_KEY: &str = include_str!("../../tests/fixtures/saml-idp-key.pem");
    const IDP_CERT: &str = include_str!("../../tests/fixtures/saml-idp-cert.pem");

    fn credentials() -> (Credentials, &'static str) {
        (
            Credentials {
                signing_key: Some(PrivateKeyPem::new(IDP_KEY)),
                signing_certificate: Some(CertificatePem::new(IDP_CERT)),
                ..Credentials::default()
            },
            IDP_CERT,
        )
    }

    #[tokio::test]
    async fn sp_initiated_logout_round_trip() {
        let (creds, _cert) = credentials();
        let idp_entity = "https://idp.example.test/metadata";
        let sp_entity = "https://sp.example.test/metadata";
        let idp = Saml::idp(
            IdpConfig::builder(EntityId::try_new(idp_entity).unwrap())
                .sso_endpoint(SsoEndpoint::redirect("https://idp.example.test/sso").unwrap())
                .slo_endpoint(SloEndpoint::post("https://idp.example.test/slo").unwrap())
                .credentials(creds)
                .validation(IdpValidationPolicy::recommended())
                .build()
                .unwrap(),
        )
        .unwrap();
        let cfg = Config {
            idp_entity_id: idp_entity.to_string(),
            idp_metadata: Some(idp.metadata_xml().to_string()),
            idp_metadata_file: None,
            idp_metadata_url: None,
            sp_entity_id: sp_entity.to_string(),
            acs_url: "https://sp.example.test/acs".to_string(),
            slo_url: "https://sp.example.test/slo".to_string(),
            sp_key: Some(IDP_KEY.to_string()),
            sp_cert: Some(IDP_CERT.to_string()),
            label: "SAML".to_string(),
            organization: None,
            default_role: "member".to_string(),
            groups_attribute: "groups".to_string(),
        };
        let sp_facade = sp(&cfg).unwrap();
        let sp_descriptor = SpDescriptor::from_metadata_xml_for(
            EntityId::try_new(sp_entity).unwrap(),
            sp_facade.metadata_xml(),
            MetadataTrustPolicy::UnsignedForCompatibility,
        )
        .unwrap();

        let started = start_logout(&cfg, "saml.user@example.test", Some("session-1".to_string()))
            .await
            .unwrap();
        let request_fields = started
            .form_fields
            .iter()
            .map(|(name, value)| FormField::new(name, value))
            .collect::<Vec<_>>();
        let request = idp
            .receive_slo(
                &sp_descriptor,
                BrowserInput::<LogoutRequest>::post(request_fields),
                SamlValidationContext::new(SystemTime::now(), ReplayPolicy::DisabledForCompatibility),
            )
            .unwrap();
        let response = idp.respond_slo(&sp_descriptor, &request, RespondSlo::post()).unwrap();
        let fields = response
            .post_form()
            .unwrap()
            .fields()
            .iter()
            .map(|field| (field.name().to_string(), field.value().to_string()))
            .collect::<Vec<_>>();

        finish_logout_response(&cfg, fields, &started.request_id).await.unwrap();
    }

    #[tokio::test]
    async fn idp_initiated_logout_round_trip() {
        let (creds, _cert) = credentials();
        let idp_entity = "https://idp.example.test/metadata";
        let sp_entity = "https://sp.example.test/metadata";
        let idp = Saml::idp(
            IdpConfig::builder(EntityId::try_new(idp_entity).unwrap())
                .sso_endpoint(SsoEndpoint::redirect("https://idp.example.test/sso").unwrap())
                .slo_endpoint(SloEndpoint::post("https://idp.example.test/slo").unwrap())
                .credentials(creds)
                .validation(IdpValidationPolicy::recommended())
                .build()
                .unwrap(),
        )
        .unwrap();
        let cfg = Config {
            idp_entity_id: idp_entity.to_string(),
            idp_metadata: Some(idp.metadata_xml().to_string()),
            idp_metadata_file: None,
            idp_metadata_url: None,
            sp_entity_id: sp_entity.to_string(),
            acs_url: "https://sp.example.test/acs".to_string(),
            slo_url: "https://sp.example.test/slo".to_string(),
            sp_key: Some(IDP_KEY.to_string()),
            sp_cert: Some(IDP_CERT.to_string()),
            label: "SAML".to_string(),
            organization: None,
            default_role: "member".to_string(),
            groups_attribute: "groups".to_string(),
        };
        let sp_facade = sp(&cfg).unwrap();
        let sp_descriptor = SpDescriptor::from_metadata_xml_for(
            EntityId::try_new(sp_entity).unwrap(),
            sp_facade.metadata_xml(),
            MetadataTrustPolicy::UnsignedForCompatibility,
        )
        .unwrap();

        let request = idp
            .start_slo(
                &sp_descriptor,
                LogoutSubject::from_name_id(NameId::new("saml.user@example.test", None)),
                StartSlo::post(),
            )
            .unwrap();
        let fields = request
            .outbound
            .post_form()
            .unwrap()
            .fields()
            .iter()
            .map(|field| (field.name().to_string(), field.value().to_string()))
            .collect::<Vec<_>>();

        let (_url, action, response) = respond_logout(&cfg, fields).await.unwrap();
        assert_eq!(action, "https://idp.example.test/slo");
        assert!(response.iter().any(|(name, _)| name == "SAMLResponse"));
    }

    #[tokio::test]
    async fn signed_login_round_trip() {
        let (creds, _cert) = credentials();
        let idp_entity = "https://idp.example.test/metadata";
        let sp_entity = "https://sp.example.test/metadata";
        let acs_url = "https://sp.example.test/acs";

        let idp = Saml::idp(
            IdpConfig::builder(EntityId::try_new(idp_entity).unwrap())
                .sso_endpoint(SsoEndpoint::redirect("https://idp.example.test/sso").unwrap())
                .slo_endpoint(SloEndpoint::post("https://idp.example.test/slo").unwrap())
                .credentials(creds)
                .validation(IdpValidationPolicy::recommended())
                .build()
                .unwrap(),
        )
        .unwrap();

        let cfg = Config {
            idp_entity_id: idp_entity.to_string(),
            idp_metadata: Some(idp.metadata_xml().to_string()),
            idp_metadata_file: None,
            idp_metadata_url: None,
            sp_entity_id: sp_entity.to_string(),
            acs_url: acs_url.to_string(),
            slo_url: "https://sp.example.test/slo".to_string(),
            sp_key: Some(IDP_KEY.to_string()),
            sp_cert: Some(IDP_CERT.to_string()),
            label: "SAML".to_string(),
            organization: None,
            default_role: "member".to_string(),
            groups_attribute: "groups".to_string(),
        };

        let sp_facade = sp(&cfg).unwrap();
        let sp_descriptor = SpDescriptor::from_metadata_xml_for(
            EntityId::try_new(sp_entity).unwrap(),
            sp_facade.metadata_xml(),
            MetadataTrustPolicy::UnsignedForCompatibility,
        )
        .unwrap();

        let started = start(&cfg).await.unwrap();
        let url = started.redirect_url.as_deref().unwrap();
        let request_id = started.request_id;
        let query = reqwest::Url::parse(url).unwrap().query().unwrap_or("").to_string();
        let received = idp
            .receive_sso(
                &sp_descriptor,
                BrowserInput::<AuthnRequest>::redirect(query),
                SamlValidationContext::new(SystemTime::now(), ReplayPolicy::DisabledForCompatibility),
            )
            .unwrap();

        let attributes = Attributes::new(vec![Attribute::new(
            "groups",
            None,
            vec![AttributeValue::new("manager")],
        )]);
        let response = idp
            .respond_sso(
                &sp_descriptor,
                &received,
                Subject::new(NameId::new("SAML.User@Example.test", None), Vec::new()),
                RespondSso::post().attributes(attributes),
            )
            .unwrap();
        let fields = response
            .post_form()
            .unwrap()
            .fields()
            .iter()
            .map(|field| (field.name().to_string(), field.value().to_string()))
            .collect::<Vec<_>>();

        let session = finish_async(&cfg, fields.clone(), &request_id).await.unwrap();
        assert_eq!(session.name_id().value(), "SAML.User@Example.test");

        // The same signed response cannot be accepted twice.
        assert!(finish_async(&cfg, fields, &request_id).await.is_err());
        let groups = session.attributes().get("groups").unwrap();
        assert_eq!(groups.values()[0].as_str(), "manager");
    }

    #[tokio::test]
    async fn falls_back_to_post_binding() {
        let (creds, _cert) = credentials();
        let idp_entity = "https://idp.example.test/metadata";
        let idp = Saml::idp(
            IdpConfig::builder(EntityId::try_new(idp_entity).unwrap())
                .sso_endpoint(SsoEndpoint::post("https://idp.example.test/sso-post").unwrap())
                .slo_endpoint(SloEndpoint::post("https://idp.example.test/slo").unwrap())
                .credentials(creds)
                .validation(IdpValidationPolicy::recommended())
                .build()
                .unwrap(),
        )
        .unwrap();
        let cfg = Config {
            idp_entity_id: idp_entity.to_string(),
            idp_metadata: Some(idp.metadata_xml().to_string()),
            idp_metadata_file: None,
            idp_metadata_url: None,
            sp_entity_id: "https://sp.example.test/metadata".to_string(),
            acs_url: "https://sp.example.test/acs".to_string(),
            slo_url: "https://sp.example.test/slo".to_string(),
            sp_key: Some(IDP_KEY.to_string()),
            sp_cert: Some(IDP_CERT.to_string()),
            label: "SAML".to_string(),
            organization: None,
            default_role: "member".to_string(),
            groups_attribute: "groups".to_string(),
        };

        let started = start(&cfg).await.unwrap();
        assert!(started.redirect_url.is_none());
        assert_eq!(
            started.form_action.as_deref(),
            Some("https://idp.example.test/sso-post")
        );
        assert!(started.form_fields.iter().any(|(name, _)| name == "SAMLRequest"));
    }

    #[tokio::test]
    async fn unsolicited_login_round_trip() {
        let (creds, _cert) = credentials();
        let idp_entity = "https://idp.example.test/metadata";
        let sp_entity = "https://sp.example.test/metadata";
        let acs_url = "https://sp.example.test/acs";

        let idp = Saml::idp(
            IdpConfig::builder(EntityId::try_new(idp_entity).unwrap())
                .sso_endpoint(SsoEndpoint::redirect("https://idp.example.test/sso").unwrap())
                .slo_endpoint(SloEndpoint::post("https://idp.example.test/slo").unwrap())
                .credentials(creds)
                .validation(IdpValidationPolicy::recommended())
                .build()
                .unwrap(),
        )
        .unwrap();
        let cfg = Config {
            idp_entity_id: idp_entity.to_string(),
            idp_metadata: Some(idp.metadata_xml().to_string()),
            idp_metadata_file: None,
            idp_metadata_url: None,
            sp_entity_id: sp_entity.to_string(),
            acs_url: acs_url.to_string(),
            slo_url: "https://sp.example.test/slo".to_string(),
            sp_key: Some(IDP_KEY.to_string()),
            sp_cert: Some(IDP_CERT.to_string()),
            label: "SAML".to_string(),
            organization: None,
            default_role: "member".to_string(),
            groups_attribute: "groups".to_string(),
        };
        let sp_facade = sp(&cfg).unwrap();
        let sp_descriptor = SpDescriptor::from_metadata_xml_for(
            EntityId::try_new(sp_entity).unwrap(),
            sp_facade.metadata_xml(),
            MetadataTrustPolicy::UnsignedForCompatibility,
        )
        .unwrap();

        let response = idp
            .initiate_sso(
                &sp_descriptor,
                Subject::new(NameId::new("idp.user@example.test", None), Vec::new()),
                RespondSso::post(),
            )
            .unwrap();
        let fields = response
            .post_form()
            .unwrap()
            .fields()
            .iter()
            .map(|field| (field.name().to_string(), field.value().to_string()))
            .collect::<Vec<_>>();
        let session = finish_unsolicited_async(&cfg, fields).await.unwrap();
        assert_eq!(session.name_id().value(), "idp.user@example.test");
    }
}
