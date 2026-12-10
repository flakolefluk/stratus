//! Development-only mock IdP for exercising the SAML SP flow.
//!
//! `cargo run --example saml_stub -- metadata` prints IdP metadata signed with
//! the test fixture key. `cargo run --example saml_stub -- respond <query>
//! <sp-metadata-file>` validates the SP AuthnRequest and prints the
//! `application/x-www-form-urlencoded` ACS body.

use saml_rs::{
    Attribute, AttributeValue, Attributes, AuthnRequest, BrowserInput, CertificatePem, Credentials, EntityId,
    FormField, IdpConfig, IdpValidationPolicy, LogoutRequest, LogoutSubject, MetadataTrustPolicy, NameId,
    PrivateKeyPem, ReplayPolicy, RespondSlo, RespondSso, Saml, SamlValidationContext, SloEndpoint, SpDescriptor,
    SsoEndpoint, StartSlo, Subject,
};
use std::time::SystemTime;

const IDP_KEY: &str = include_str!("../tests/fixtures/saml-idp-key.pem");
const IDP_CERT: &str = include_str!("../tests/fixtures/saml-idp-cert.pem");
const IDP_ENTITY: &str = "https://idp.example.test/metadata";

fn idp() -> Saml<saml_rs::Idp> {
    let credentials = Credentials {
        signing_key: Some(PrivateKeyPem::new(IDP_KEY)),
        signing_certificate: Some(CertificatePem::new(IDP_CERT)),
        ..Credentials::default()
    };
    Saml::idp(
        IdpConfig::builder(EntityId::try_new(IDP_ENTITY).unwrap())
            .sso_endpoint(SsoEndpoint::redirect("https://idp.example.test/sso").unwrap())
            .slo_endpoint(SloEndpoint::post("https://idp.example.test/slo").unwrap())
            .credentials(credentials)
            .validation(IdpValidationPolicy::recommended())
            .build()
            .unwrap(),
    )
    .unwrap()
}

fn encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                if let Ok(byte) = u8::from_str_radix(&value[index + 1..index + 3], 16) {
                    decoded.push(byte);
                    index += 3;
                    continue;
                }
                decoded.push(bytes[index]);
                index += 1;
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).to_string()
}

fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    match args.get(1).map(String::as_str) {
        Some("metadata") | Some("metadata-post") => {
            if args.get(1).map(String::as_str) == Some("metadata-post") {
                let credentials = Credentials {
                    signing_key: Some(PrivateKeyPem::new(IDP_KEY)),
                    signing_certificate: Some(CertificatePem::new(IDP_CERT)),
                    ..Credentials::default()
                };
                let idp = Saml::idp(
                    IdpConfig::builder(EntityId::try_new(IDP_ENTITY).unwrap())
                        .sso_endpoint(SsoEndpoint::post("https://idp.example.test/sso").unwrap())
                        .slo_endpoint(SloEndpoint::post("https://idp.example.test/slo").unwrap())
                        .credentials(credentials)
                        .validation(IdpValidationPolicy::recommended())
                        .build()
                        .unwrap(),
                )
                .unwrap();
                println!("{}", idp.metadata_xml());
            } else {
                println!("{}", idp().metadata_xml());
            }
        }
        Some("respond") => {
            let query = args.get(2).expect("query string");
            let sp_metadata = std::fs::read_to_string(args.get(3).expect("SP metadata file")).unwrap();
            let sp_entity = args
                .get(4)
                .map(String::as_str)
                .unwrap_or("http://127.0.0.1:8000/auth/saml/metadata");
            let sp = SpDescriptor::from_metadata_xml_for(
                EntityId::try_new(sp_entity).unwrap(),
                &sp_metadata,
                MetadataTrustPolicy::UnsignedForCompatibility,
            )
            .unwrap();
            let received = idp()
                .receive_sso(
                    &sp,
                    BrowserInput::<AuthnRequest>::redirect(query),
                    SamlValidationContext::new(SystemTime::now(), ReplayPolicy::DisabledForCompatibility),
                )
                .unwrap();
            let attributes = Attributes::new(vec![
                Attribute::new("groups", None, vec![AttributeValue::new("manager")]),
                Attribute::new("displayName", None, vec![AttributeValue::new("SAML Live User")]),
            ]);
            let response = idp()
                .respond_sso(
                    &sp,
                    &received,
                    Subject::new(NameId::new("saml.live@example.test", None), Vec::new()),
                    RespondSso::post().attributes(attributes),
                )
                .unwrap();
            let form = response.post_form().unwrap();
            let body = form
                .fields()
                .iter()
                .map(|field| format!("{}={}", encode(field.name()), encode(field.value())))
                .collect::<Vec<_>>()
                .join("&");
            println!("{body}");
        }
        Some("respond-unsolicited") => {
            let sp_metadata = std::fs::read_to_string(args.get(2).expect("SP metadata file")).unwrap();
            let sp_entity = args
                .get(3)
                .map(String::as_str)
                .unwrap_or("http://127.0.0.1:8000/auth/saml/metadata");
            let sp = SpDescriptor::from_metadata_xml_for(
                EntityId::try_new(sp_entity).unwrap(),
                &sp_metadata,
                MetadataTrustPolicy::UnsignedForCompatibility,
            )
            .unwrap();
            let response = idp()
                .initiate_sso(
                    &sp,
                    Subject::new(NameId::new("idp.live@example.test", None), Vec::new()),
                    RespondSso::post(),
                )
                .unwrap();
            let form = response.post_form().unwrap();
            let body = form
                .fields()
                .iter()
                .map(|field| format!("{}={}", encode(field.name()), encode(field.value())))
                .collect::<Vec<_>>()
                .join("&");
            println!("{body}");
        }
        Some("respond-logout") => {
            let body = args.get(2).expect("logout request body");
            let sp_metadata = std::fs::read_to_string(args.get(3).expect("SP metadata file")).unwrap();
            let sp_entity = args
                .get(4)
                .map(String::as_str)
                .unwrap_or("http://127.0.0.1:8000/auth/saml/metadata");
            let sp = SpDescriptor::from_metadata_xml_for(
                EntityId::try_new(sp_entity).unwrap(),
                &sp_metadata,
                MetadataTrustPolicy::UnsignedForCompatibility,
            )
            .unwrap();
            let fields = body
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .map(|(name, value)| FormField::new(decode(name), decode(value)))
                .collect::<Vec<_>>();
            let request = idp()
                .receive_slo(
                    &sp,
                    BrowserInput::<LogoutRequest>::post(fields),
                    SamlValidationContext::new(SystemTime::now(), ReplayPolicy::DisabledForCompatibility),
                )
                .unwrap();
            let response = idp().respond_slo(&sp, &request, RespondSlo::post()).unwrap();
            let form = response.post_form().unwrap();
            let body = form
                .fields()
                .iter()
                .map(|field| format!("{}={}", encode(field.name()), encode(field.value())))
                .collect::<Vec<_>>()
                .join("&");
            println!("{body}");
        }
        Some("logout") => {
            let sp_metadata = std::fs::read_to_string(args.get(2).expect("SP metadata file")).unwrap();
            let sp_entity = args
                .get(3)
                .map(String::as_str)
                .unwrap_or("http://127.0.0.1:8000/auth/saml/metadata");
            let sp = SpDescriptor::from_metadata_xml_for(
                EntityId::try_new(sp_entity).unwrap(),
                &sp_metadata,
                MetadataTrustPolicy::UnsignedForCompatibility,
            )
            .unwrap();
            let request = idp()
                .start_slo(
                    &sp,
                    LogoutSubject::from_name_id(NameId::new("saml.live@example.test", None)),
                    StartSlo::post(),
                )
                .unwrap();
            let form = request.outbound.post_form().unwrap();
            let body = form
                .fields()
                .iter()
                .map(|field| format!("{}={}", encode(field.name()), encode(field.value())))
                .collect::<Vec<_>>()
                .join("&");
            println!("{body}");
        }
        _ => eprintln!(
            "usage: saml_stub metadata | saml_stub respond <query> <sp-metadata-file> [sp-entity] | saml_stub respond-unsolicited <sp-metadata-file> [sp-entity] | saml_stub respond-logout <body> <sp-metadata-file> [sp-entity] | saml_stub logout <sp-metadata-file> [sp-entity]"
        ),
    }
}
