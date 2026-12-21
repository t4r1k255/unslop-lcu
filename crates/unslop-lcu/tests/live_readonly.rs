//! Optional diagnostic. Never start LcuHandle here: it can automatically close the UX.
use unslop_proto::QueueDto;

#[test]
#[ignore = "requires a running League client"]
fn inspect_live_queues_and_ux() {
    let (_, lock) = unslop_lcu::discover_lockfile(None).expect("League lockfile");
    let agent = unslop_lcu::tls::build_loopback_agent();
    let get = |path: &str| {
        let url = format!("{}{path}", lock.base_https_url());
        unslop_lcu::tls::ensure_loopback_url(&url).unwrap();
        let mut response = agent
            .get(&url)
            .header("Authorization", &lock.basic_auth_header())
            .call()
            .expect("local LCU request");
        assert_eq!(response.status().as_u16(), 200, "{path}");
        response.body_mut().read_json::<serde_json::Value>().unwrap()
    };
    let ux = get("/riotclient/ux-state");
    println!("UX: {}", ux.as_str().unwrap_or("unknown"));
    let queues = get("/lol-game-queues/v1/queues");
    let mut count = 0;
    for row in queues.as_array().expect("queue list") {
        if row["isVisible"] == true && row["isCustom"] == false {
            let queue: QueueDto = serde_json::from_value(row.clone()).expect("queue schema");
            if queue.id > 0 && queue.available() {
                println!("{}", queue.label());
                count += 1;
            }
        }
    }
    assert!(count > 0, "no visible matchmaking queues");
}
