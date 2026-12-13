//! The ceremony state machine against a stand-in authenticator: what is asked, what reaches
//! the DevTools protocol, what the bridge hears and what lands in the vault.

use std::sync::Arc;

use axion_vault::{DeviceKey, KdfParams};

use super::*;

const TAB: &str = "https://login.example.com/signin";
const ORIGIN: &str = "https://login.example.com";
const PASSWORD: &str = "test-only-pass";

fn passwords() -> Passwords {
    let dir = tempfile::tempdir().expect("temp dir");
    let device: Arc<dyn DeviceKey> = Arc::new(axion_vault::MemoryDeviceKey::random());
    let mut passwords = Passwords::new(&dir.path().join("vault.sqlite"), device, "Test");
    std::mem::forget(dir);
    passwords.vault_mut().expect("vault").setup_with(PASSWORD, KdfParams::TEST).expect("setup");
    passwords
}

fn message(json: &str) -> String {
    format!("{}{json}", request::PREFIX)
}

fn create_message(id: &str, rp: &str, extra: &str) -> String {
    message(&format!(
        r#"{{"op":"create","id":"{id}","origin":"{ORIGIN}","top":true,"rpId":"{rp}","rpName":"Ex",
        "user":{{"id":"AQID","name":"ada@example.com","displayName":"Ada"}},"exclude":[],"attachment":"",
        "uv":"preferred","timeout":60000{extra}}}"#
    ))
}

fn get_message(id: &str, allow: &str, conditional: bool) -> String {
    message(&format!(
        r#"{{"op":"get","id":"{id}","origin":"{ORIGIN}","top":true,"rpId":"example.com","allow":{allow},
        "uv":"preferred","conditional":{conditional},"timeout":60000}}"#
    ))
}

/// What reached the outside: answers to the bridge and DevTools commands (method, params).
#[derive(Default, Debug)]
struct World {
    answers: Vec<String>,
    commands: Vec<(String, String)>,
    next_id: u32,
}

/// Plays the browser: sends every command, answers it with `reply`, until nothing is left.
fn drive(
    pk: &mut Passkeys,
    passwords: &mut Passwords,
    _view: ViewId,
    world: &mut World,
    reply: &dyn Fn(&str) -> (bool, String),
) {
    loop {
        let out = pk.take_out();
        if out.is_empty() {
            return;
        }
        let mut results = Vec::new();
        for o in out {
            match o {
                Out::Script { script, .. } => {
                    let verdict = script.split('\'').nth(5).unwrap_or_default().to_owned();
                    world.answers.push(verdict);
                }
                Out::Cdp { view: v, method, params } => {
                    world.next_id += 1;
                    pk.sent(v, world.next_id);
                    world.commands.push((method.to_owned(), params.to_string()));
                    results.push((v, world.next_id, reply(method)));
                }
            }
        }
        for (v, id, (ok, result)) in results {
            pk.devtools_result(passwords, v, id, ok, &result);
        }
    }
}

const KEY_B64: &str = "dGVzdC1vbmx5LXBrY3M4";

/// A stand-in authenticator: after a creation it holds credential 0x0909, after a sign-in the
/// loaded one with counter 7.
fn authenticator(method: &str) -> (bool, String) {
    match method {
        "WebAuthn.addVirtualAuthenticator" => (true, r#"{"authenticatorId":"auth-1"}"#.into()),
        "WebAuthn.getCredentials" => (
            true,
            format!(
                r#"{{"credentials":[{{"credentialId":"CQk=","isResidentCredential":true,"rpId":"login.example.com",
                "privateKey":"{KEY_B64}","userHandle":"AQID","signCount":1,"backupEligibility":false,
                "backupState":false,"userName":"ada@example.com","userDisplayName":"Ada"}},
                {{"credentialId":"BAQ=","rpId":"example.com","privateKey":"{KEY_B64}","signCount":7}}]}}"#
            ),
        ),
        _ => (true, "{}".into()),
    }
}

fn methods(world: &World) -> Vec<&str> {
    world.commands.iter().map(|(m, _)| m.as_str()).collect()
}

#[test]
fn a_passkey_is_created_after_asking_and_stored_in_the_vault() {
    let config = Config::default();
    let mut passwords = passwords();
    let mut pk = Passkeys::new("__k".into());
    let mut world = World::default();
    let view = ViewId(1);
    pk.message(&config, &passwords, view, (TAB, false), &create_message("a1", "login.example.com", ""));
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert!(
        world.commands.is_empty() && world.answers.is_empty(),
        "nothing happens before the user says yes"
    );
    assert_eq!(
        pk.prompt_view(&config, &passwords, view),
        Some(PromptView::Create {
            rp: "login.example.com".into(),
            user: "ada@example.com".into(),
            private: false,
            password: true,
            error: None
        })
    );
    assert_eq!(pk.prompt_view(&config, &passwords, ViewId(2)), None, "only the asking tab shows it");
    // A wrong password: the prompt says so and stays.
    pk.set_prompt_password("wrong");
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Confirm(0));
    assert!(matches!(
        pk.prompt_view(&config, &passwords, view),
        Some(PromptView::Create { error: Some(_), .. })
    ));
    assert!(pk.take_out().is_empty());
    pk.set_prompt_password(PASSWORD);
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Confirm(0));
    assert_eq!(pk.prompt_view(&config, &passwords, view), None);
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(methods(&world), ["WebAuthn.enable", "WebAuthn.addVirtualAuthenticator"]);
    let options: Value = serde_json::from_str(&world.commands[1].1).unwrap();
    assert_eq!(options["options"]["transport"], "internal");
    assert_eq!(options["options"]["isUserVerified"], true, "verified with the password");
    assert_eq!(options["options"]["automaticPresenceSimulation"], true);
    assert_eq!(world.answers, ["proceed"]);
    // The page's call worked: the authenticator is read and removed.
    pk.message(
        &config,
        &passwords,
        view,
        (TAB, false),
        &message(r#"{"op":"done","id":"a1","ok":true,"credential":"CQk"}"#),
    );
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(&methods(&world)[2..], ["WebAuthn.getCredentials", "WebAuthn.disable"]);
    assert!(!pk.busy(), "the ceremony is over");
    let vault = passwords.vault().unwrap();
    assert_eq!(vault.passkeys().len(), 1, "only the new credential of this RP is stored");
    let stored = &vault.passkeys()[0].data;
    assert_eq!(stored.rp_id, "login.example.com");
    assert_eq!(stored.credential_id, vec![9, 9]);
    assert_eq!(stored.user_handle, vec![1, 2, 3]);
    assert_eq!(stored.user_name, "ada@example.com");
    assert_eq!(stored.private_key, b"test-only-pkcs8");
    assert_eq!(stored.sign_count, 1);
}

fn stored_passkey(passwords: &mut Passwords, cred: u8, user: &str) -> String {
    passwords
        .vault_mut()
        .unwrap()
        .add_passkey(Passkey {
            credential_id: vec![cred; 2],
            rp_id: "example.com".into(),
            user_handle: user.as_bytes().to_vec(),
            user_name: user.into(),
            private_key: b"test-only-pkcs8".to_vec(),
            sign_count: 3,
            ..Passkey::default()
        })
        .unwrap()
}

#[test]
fn sign_in_loads_only_the_picked_passkey_and_counts() {
    let config = Config::default();
    let mut passwords = passwords();
    let _other = stored_passkey(&mut passwords, 1, "bob");
    let ada = stored_passkey(&mut passwords, 4, "ada");
    let mut pk = Passkeys::new("__k".into());
    let mut world = World::default();
    let view = ViewId(3);
    pk.message(&config, &passwords, view, (TAB, false), &get_message("b2", "[]", false));
    let Some(PromptView::SignIn { accounts, password: true, .. }) = pk.prompt_view(&config, &passwords, view)
    else {
        panic!("a sign-in prompt");
    };
    assert_eq!(accounts, ["ada", "bob"]);
    pk.set_prompt_password(PASSWORD);
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Confirm(0));
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(
        methods(&world),
        ["WebAuthn.enable", "WebAuthn.addVirtualAuthenticator", "WebAuthn.addCredential"]
    );
    let added: Value = serde_json::from_str(&world.commands[2].1).unwrap();
    assert_eq!(added["authenticatorId"], "auth-1");
    assert_eq!(added["credential"]["credentialId"], "BAQ=", "ada's passkey, and only it");
    assert_eq!(added["credential"]["rpId"], "example.com");
    assert_eq!(added["credential"]["signCount"], 3);
    assert_eq!(world.answers, ["proceed"]);
    pk.message(
        &config,
        &passwords,
        view,
        (TAB, false),
        &message(r#"{"op":"done","id":"b2","ok":true,"credential":"BAQ"}"#),
    );
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    let entry = passwords.vault().unwrap().passkey(&ada).unwrap();
    assert_eq!(entry.data.sign_count, 7, "the authenticator's new counter");
    assert!(entry.data.last_used > 0);
    assert_eq!(passwords.vault().unwrap().passkeys().len(), 2, "nothing new stored at a sign-in");
}

#[test]
fn allow_credentials_narrow_the_list_and_security_keys_pass() {
    let config = Config::default();
    let mut passwords = passwords();
    stored_passkey(&mut passwords, 1, "bob");
    stored_passkey(&mut passwords, 4, "ada");
    let mut pk = Passkeys::new("__k".into());
    let view = ViewId(1);
    pk.message(
        &config,
        &passwords,
        view,
        (TAB, false),
        &get_message("c1", r#"[{"id":"BAQ","transports":["internal"]}]"#, false),
    );
    assert!(
        matches!(pk.prompt_view(&config, &passwords, view), Some(PromptView::SignIn { accounts, .. }) if accounts == ["ada"])
    );
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Cancel);
    let mut world = World::default();
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(world.answers, ["deny"]);
    // Only someone else's security keys named: Chromium's turn.
    pk.message(
        &config,
        &passwords,
        view,
        (TAB, false),
        &get_message("c2", r#"[{"id":"Bwc","transports":["usb","nfc"]}]"#, false),
    );
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(world.answers, ["deny", "pass"]);
    assert!(!pk.busy());
    // None of ours for the site: the prompt says so, no authenticator is set up.
    pk.message(
        &config,
        &passwords,
        view,
        (TAB, false),
        &get_message("c3", r#"[{"id":"CAg","transports":["internal"]}]"#, false),
    );
    assert_eq!(
        pk.prompt_view(&config, &passwords, view),
        Some(PromptView::NoPasskey { rp: "example.com".into() })
    );
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Confirm(0));
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Cancel);
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(world.answers, ["deny", "pass", "deny"]);
    assert!(world.commands.is_empty());
}

#[test]
fn requests_that_are_not_ours_pass_and_floods_are_refused() {
    let mut config = Config::default();
    let mut passwords = passwords();
    let mut pk = Passkeys::new("__k".into());
    let mut world = World::default();
    let view = ViewId(1);
    // A frame of another site; an RP ID of another site; a security key; Settings off.
    pk.message(
        &config,
        &passwords,
        view,
        (TAB, false),
        &create_message("d1", "login.example.com", "").replace(ORIGIN, "https://ads.example.net"),
    );
    pk.message(&config, &passwords, view, (TAB, false), &create_message("d2", "google.com", ""));
    pk.message(
        &config,
        &passwords,
        view,
        (TAB, false),
        &create_message("d3", "example.com", "")
            .replace(r#""attachment":"""#, r#""attachment":"cross-platform""#),
    );
    config.passkeys.enabled = false;
    pk.message(&config, &passwords, view, (TAB, false), &create_message("d4", "example.com", ""));
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(world.answers, ["pass", "pass", "pass", "pass"]);
    assert!(!pk.busy());
    config.passkeys.enabled = true;
    config.passkeys.max_prompts_per_minute = 2;
    for (i, id) in ["e1", "e2", "e3"].iter().enumerate() {
        pk.message(&config, &passwords, view, (TAB, false), &create_message(id, "example.com", ""));
        if i < 2 {
            // A second request while one is open: busy.
            pk.message(&config, &passwords, view, (TAB, false), &create_message("ee", "example.com", ""));
            pk.prompt_action(&config, &mut passwords, view, PromptAction::Cancel);
        }
    }
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(&world.answers[4..], ["busy", "deny", "busy", "deny", "deny"]);
    assert_eq!(pk.prompt_view(&config, &passwords, view), None, "the third was refused without a prompt");
}

#[test]
fn conditional_requests_wait_for_a_field_and_private_windows_warn() {
    let mut config = Config::default();
    let mut passwords = passwords();
    let mut pk = Passkeys::new("__k".into());
    let mut world = World::default();
    let view = ViewId(1);
    pk.message(&config, &passwords, view, (TAB, false), &get_message("f1", "[]", true));
    pk.message(&config, &passwords, view, (TAB, false), &message(r#"{"op":"focus","id":"f1"}"#));
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(world.answers, ["wait"]);
    assert_eq!(pk.prompt_view(&config, &passwords, view), None, "no passkey for the site: no list");
    stored_passkey(&mut passwords, 4, "ada");
    pk.message(&config, &passwords, view, (TAB, false), &message(r#"{"op":"focus","id":"f1"}"#));
    assert!(matches!(pk.prompt_view(&config, &passwords, view), Some(PromptView::SignIn { .. })));
    // The page went elsewhere: prompt and request are gone.
    pk.navigated(view, "https://login.example.com/home");
    assert_eq!(pk.prompt_view(&config, &passwords, view), None);
    pk.message(&config, &passwords, view, (TAB, false), &message(r#"{"op":"focus","id":"f1"}"#));
    assert_eq!(pk.prompt_view(&config, &passwords, view), None);
    // Private windows: saving is not the default.
    pk.message(&config, &passwords, view, (TAB, true), &create_message("0a01", "example.com", ""));
    assert!(matches!(
        pk.prompt_view(&config, &passwords, view),
        Some(PromptView::Create { private: true, .. })
    ));
    config.passkeys.save_in_private = true;
    assert!(matches!(
        pk.prompt_view(&config, &passwords, view),
        Some(PromptView::Create { private: false, .. })
    ));
    // Unanswered: given up as "Cancel".
    pk.tick(Instant::now() + Duration::from_secs(3600));
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(world.answers, ["wait", "deny"]);
    assert!(!pk.busy());
}

#[test]
fn a_locked_vault_unlocks_in_the_prompt_and_failures_clean_up() {
    let mut config = Config::default();
    let mut passwords = passwords();
    stored_passkey(&mut passwords, 4, "ada");
    passwords.lock();
    let mut pk = Passkeys::new("__k".into());
    let mut world = World::default();
    let view = ViewId(1);
    pk.message(&config, &passwords, view, (TAB, false), &get_message("0b01", "[]", false));
    assert!(
        matches!(pk.prompt_view(&config, &passwords, view), Some(PromptView::SignIn { accounts, password: true, .. }) if accounts.is_empty())
    );
    pk.set_prompt_password(PASSWORD);
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Confirm(0));
    assert!(passwords.is_unlocked());
    // One passkey for the site: straight on.
    let failing = |method: &str| {
        if method == "WebAuthn.addCredential" {
            (false, r#"{"message":"bad key"}"#.to_owned())
        } else {
            authenticator(method)
        }
    };
    drive(&mut pk, &mut passwords, view, &mut world, &failing);
    assert_eq!(methods(&world).last(), Some(&"WebAuthn.disable"));
    assert_eq!(world.answers, ["deny"], "a failed setup is a NotAllowedError for the page");
    assert!(!pk.busy());
    // Unlocked and verification not required: a click is enough.
    config.passkeys.require_unlock = false;
    pk.message(&config, &passwords, view, (TAB, false), &get_message("0b02", "[]", false));
    assert!(matches!(
        pk.prompt_view(&config, &passwords, view),
        Some(PromptView::SignIn { password: false, .. })
    ));
    pk.prompt_action(&config, &mut passwords, view, PromptAction::Confirm(0));
    let mut world = World::default();
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    let options: Value = serde_json::from_str(&world.commands[1].1).unwrap();
    assert_eq!(options["options"]["isUserVerified"], false, "no UV flag without the password");
    // The page aborts while the call runs: the authenticator goes.
    pk.message(&config, &passwords, view, (TAB, false), &message(r#"{"op":"cancel","id":"0b02"}"#));
    drive(&mut pk, &mut passwords, view, &mut world, &authenticator);
    assert_eq!(methods(&world).last(), Some(&"WebAuthn.disable"));
    assert!(!pk.busy());
}

/// Two tabs signing in with the same passkey: the second authenticator is set up only after
/// the first is gone, so it starts from the stored (grown) counter.
#[test]
fn ceremonies_run_one_at_a_time() {
    let config = Config::default();
    let mut passwords = passwords();
    let ada = stored_passkey(&mut passwords, 4, "ada");
    let mut pk = Passkeys::new("__k".into());
    let (one, two) = (ViewId(1), ViewId(2));
    for (view, id) in [(one, "01"), (two, "02")] {
        pk.message(&config, &passwords, view, (TAB, false), &get_message(id, "[]", false));
        pk.set_prompt_password(PASSWORD);
        pk.prompt_action(&config, &mut passwords, view, PromptAction::Confirm(0));
    }
    // Only the first tab's authenticator is set up.
    let mut world = World::default();
    drive(&mut pk, &mut passwords, one, &mut world, &authenticator);
    assert_eq!(
        methods(&world),
        ["WebAuthn.enable", "WebAuthn.addVirtualAuthenticator", "WebAuthn.addCredential"]
    );
    assert_eq!(world.answers, ["proceed"]);
    pk.message(
        &config,
        &passwords,
        one,
        (TAB, false),
        &message(r#"{"op":"done","id":"01","ok":true,"credential":"BAQ"}"#),
    );
    drive(&mut pk, &mut passwords, one, &mut world, &authenticator);
    assert_eq!(passwords.vault().unwrap().passkey(&ada).unwrap().data.sign_count, 7);
    // The first closed, then the second started, loading the counter the first left.
    assert_eq!(
        &methods(&world)[3..],
        [
            "WebAuthn.getCredentials",
            "WebAuthn.disable",
            "WebAuthn.enable",
            "WebAuthn.addVirtualAuthenticator",
            "WebAuthn.addCredential"
        ]
    );
    let added: Value = serde_json::from_str(&world.commands[7].1).unwrap();
    assert_eq!(added["credential"]["signCount"], 7);
    assert_eq!(world.answers, ["proceed", "proceed"]);
}

#[test]
fn the_page_script_is_empty_when_off() {
    let mut config = axion_config::Passkeys::default();
    let script = page_script("__k", &config);
    assert!(script.contains("'__k'") && script.contains("60000") && !script.contains("__PASS_MS__"));
    config.enabled = false;
    assert!(page_script("__k", &config).is_empty());
}

#[test]
fn the_bridge_behaves_in_node() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/passkeys");
    let output = std::process::Command::new("node")
        .arg(dir.join("bridge_test.js"))
        .arg(dir.join("bridge.js"))
        .output();
    let Ok(output) = output else {
        eprintln!("node is not installed: the bridge test is skipped");
        return;
    };
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
