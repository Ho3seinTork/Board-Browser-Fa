//! Which awake cards to put to sleep to save memory.

/// What the policy needs to know about one awake card.
#[derive(Clone, Debug)]
pub struct AwakeCard {
    pub id: String,
    /// Seconds since the user last used the card.
    pub idle_secs: u64,
    /// The card has keyboard focus or was just used: never put to sleep.
    pub protected: bool,
    /// Playing sound (a video or music): not put to sleep for being idle.
    pub playing_audio: bool,
}

/// Cards to sleep now, given the auto-sleep timeout (0 = off) and the most
/// cards that may be awake (0 = no limit). Idle ones go first; then, while
/// too many are awake, the least recently used ones that are not protected.
pub fn cards_to_sleep(cards: &[AwakeCard], auto_sleep_minutes: u32, max_awake: u32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if auto_sleep_minutes > 0 {
        let limit = auto_sleep_minutes as u64 * 60;
        for c in cards {
            if !c.protected && !c.playing_audio && c.idle_secs >= limit {
                out.push(c.id.clone());
            }
        }
    }
    if max_awake > 0 {
        let awake_after = cards.len() - out.len();
        if awake_after > max_awake as usize {
            let mut extra = awake_after - max_awake as usize;
            let mut rest: Vec<&AwakeCard> = cards
                .iter()
                .filter(|c| !out.contains(&c.id) && !c.protected)
                .collect();
            // Silent cards before ones playing sound, then oldest first.
            rest.sort_by(|a, b| {
                a.playing_audio
                    .cmp(&b.playing_audio)
                    .then(b.idle_secs.cmp(&a.idle_secs))
            });
            for c in rest {
                if extra == 0 {
                    break;
                }
                out.push(c.id.clone());
                extra -= 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, idle: u64, protected: bool, audio: bool) -> AwakeCard {
        AwakeCard {
            id: id.into(),
            idle_secs: idle,
            protected,
            playing_audio: audio,
        }
    }

    #[test]
    fn idle_cards_sleep() {
        let cards = [
            c("a", 10, false, false),
            c("b", 20 * 60, false, false),
            c("c", 30 * 60, true, false),
        ];
        assert_eq!(cards_to_sleep(&cards, 15, 0), vec!["b"]);
        assert!(cards_to_sleep(&cards, 0, 0).is_empty());
    }

    #[test]
    fn audio_keeps_card_awake() {
        let cards = [c("yt", 3600, false, true)];
        assert!(cards_to_sleep(&cards, 1, 0).is_empty());
    }

    #[test]
    fn cap_sleeps_least_recently_used() {
        let cards = [
            c("a", 100, false, false),
            c("b", 500, false, false),
            c("c", 50, true, false),
            c("d", 900, false, true),
            c("e", 300, false, false),
        ];
        // 5 awake, cap 2: three must go; protected "c" stays, audio "d" goes last.
        let out = cards_to_sleep(&cards, 0, 2);
        assert_eq!(out, vec!["b", "e", "a"]);
    }

    #[test]
    fn cap_counts_idle_sleepers() {
        let cards = [
            c("a", 9999, false, false),
            c("b", 1, false, false),
            c("c", 2, false, false),
        ];
        assert_eq!(cards_to_sleep(&cards, 60, 2), vec!["a"]);
    }

    #[test]
    fn cap_cannot_touch_protected() {
        let cards = [c("a", 1, true, false), c("b", 1, true, false)];
        assert!(cards_to_sleep(&cards, 0, 1).is_empty());
    }
}
