use super::*;
use engine_app::platform::{Commands, Input, InputEvent, InputTimestamp};
use std::time::Duration;

#[test]
fn rebound_key_drives_vehicle_with_authored_stride() {
    let scene = ron::from_str(
        r#"(schema_version:1,nodes:[(parent:None,data:(
        id:"vehicle", components:{"Vehicle":{"stride":Number(1.25)}}, systems:(input:Some("KeyE")),
    ))])"#,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = prepare_game(&scene, "racer", &dir.path().join("play.ron")).unwrap();
    let mut sim = app.into_simulation();
    let mut ids = Vec::new();
    Commands::default().create_windows(&[WindowDesc::default()], &mut ids);
    for (key, expected) in [(KeyCode::Space, 0.0), (KeyCode::KeyE, 1.25)] {
        sim.queue_input([InputEvent {
            window: ids[0],
            timestamp: InputTimestamp::Received(Duration::ZERO),
            input: Input::Key {
                key: PhysicalKey::Code(key),
                pressed: true,
                repeat: false,
            },
        }]);
        assert_eq!(sim.advance(Duration::from_nanos(16_666_667)), 1);
        let mut positions = Vec::new();
        sim.world()
            .query::<(&Control, &Transform)>()
            .for_each(|_, (_, t)| positions.push(t.translation.x));
        assert_eq!(positions, [expected]);
    }
}
