use engine_app::{App, Plugin};
use engine_audio::{Audio, Clip};

use crate::{
    assets::{COIN_SOUND, GameAssets},
    game::CoinPickups,
};

pub(crate) struct CoinAudio<'a>(pub &'a GameAssets);

impl Plugin for CoinAudio<'_> {
    fn build(&self, app: &mut App) {
        let clip = match self
            .0
            .get(COIN_SOUND)
            .and_then(|bytes| Clip::from_wav(&bytes))
        {
            Ok(clip) => clip,
            Err(error) => {
                eprintln!("platformer: loading coin.wav ({COIN_SOUND}): {error}");
                return;
            }
        };
        let mut audio = match Audio::open() {
            Ok(audio) => audio,
            Err(error) => {
                eprintln!("platformer: {error}");
                return;
            }
        };
        let schedule = app.schedule_mut();
        let stage = schedule.add_stage();
        schedule.add_system(stage, move |_, _, step, _| {
            let pickups = step.resources().get::<CoinPickups>().unwrap().0;
            if pickups > 0
                && let Err(error) = audio.play(&vec![&clip; pickups])
            {
                eprintln!("platformer: playing coin.wav ({COIN_SOUND}): {error}");
            }
        });
    }
}
