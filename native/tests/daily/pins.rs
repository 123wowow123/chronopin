// Only invoked inside the isolated page cycle. Relay the web service through
// loopback so the API client keeps its ordinary origin validation.
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use tokio::net::{TcpListener, TcpStream};
async fn relay() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut web = TcpStream::connect("cp-test-web:3080").await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut client, &mut web).await;
            });
        }
    });
    base
}
async fn invoke(base: &str, token: &str, name: &str, input: Value) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jobs"));
    cmd.args(["jobs:mcp", "--run", "995521"])
        .env("CHRONOPIN_ADMIN_TOKEN", token)
        .env("CHRONOPIN_JOBS_ORIGIN", base)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    writeln!(child.stdin.take().unwrap(),"{}",json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":input}})).unwrap();
    let output = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap();
    assert!(output.status.success());
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["result"].clone()
}
pub(super) async fn check(db: &tokio_postgres::Client, token: &str) {
    db.batch_execute(r#"INSERT INTO "User"(id,"userName","firstName","lastName",email,role) VALUES(995522,'@TechDesk','Tech','Desk','desk@example.invalid','user');
 INSERT INTO "JobRun"(id,"jobId",slot,trigger,status) VALUES (995521,'news','daily-api','manual','running')"#).await.unwrap();
    let base = relay().await;
    let mut specials = Command::new(env!("CARGO_BIN_EXE_jobs"));
    specials
        .args(["restaurants:specials", "list", "--url", &base])
        .env("CHRONOPIN_ADMIN_TOKEN", token);
    let output = tokio::task::spawn_blocking(move || specials.output().unwrap())
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(serde_json::from_slice::<Value>(&output.stdout).unwrap()["venues"].is_array());
    let input = json!({"curator":"@TechDesk","why":"test pin","pin":{"title":"Launch date","allDay":true,"dateConfidence":"scheduled","utcStartDateTime":"2030-03-01T00:00:00Z","sourceUrl":"https://example.org/daily-api","userId":994001,"description":"keep me"}});
    let result = invoke(&base, token, "create_pin", input.clone()).await;
    assert_eq!(result["isError"], false, "{result}");
    let row = db
        .query_one(
            r#"SELECT id,"userId" FROM "Pin" WHERE "sourceUrl"='https://example.org/daily-api'"#,
            &[],
        )
        .await
        .unwrap();
    let id = row.get::<_, i32>(0);
    assert_eq!(row.get::<_, i32>(1), 995522);
    let duplicate = invoke(&base, token, "create_pin", input).await;
    assert_eq!(duplicate["isError"], true);
    let update = json!({"pinId":id,"patch":{"title":"Revised launch date","addReferences":[{"url":"https://example.org/reference","confidence":90}]},"reason":"updated by issuer"});
    let saved = invoke(&base, token, "update_pin", update).await;
    assert_eq!(saved["isError"], false, "{saved}");
    db.query_one(r#"SELECT p.id FROM "Pin" p JOIN "PinReference" r ON r."pinId"=p.id WHERE p.id=$1 AND p."userId"=995522 AND p.description='keep me' AND p.title='Revised launch date' AND r.url='https://example.org/reference'"#,&[&id]).await.unwrap();
    assert_eq!(db.execute(r#"UPDATE "JobRun" SET status='ok',"utcFinishedDateTime"=now() WHERE id=995521 AND jsonb_array_length(actions)=2"#,&[]).await.unwrap(),1);
    let closed = invoke(
        &base,
        token,
        "update_pin",
        json!({"pinId":id,"patch":{"title":"Denied"},"reason":"closed"}),
    )
    .await;
    assert_eq!(closed["isError"], true);
}
