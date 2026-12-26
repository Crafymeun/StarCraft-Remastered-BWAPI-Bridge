use std::time::{Duration, Instant};

use super::{rule, Deadline, Kind, Retry, Settle};
use crate::battlenet::Driver;

/// A lobby that showed an error popup is not started again before this, as in BWAPI.
pub(crate) const RECOVER: Retry = Retry::new(Duration::from_secs(2), 0);

impl Settle {
    pub(crate) fn wait(self, base: Duration) -> Duration {
        match self {
            Self::Half => base / 2,
            Self::Full => base,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CreateStep {
    Climb,
    Descend(usize),
    Pick,
    Settings,
    Ready,
}

pub(crate) enum LobbyStep {
    Watch,
    Race,
    Slots,
    Ready,
    Starting,
    Recovering,
}

pub(crate) enum Phase {
    Begin,
    Walking,
    ToMainMenu,
    Listing {
        list: usize,
        wait: Deadline,
    },
    Connecting {
        dialog: usize,
        answered: bool,
    },
    Leaving {
        screen: usize,
    },
    /// `opened_from` is the map list's folder label when a folder was opened: the list is the new folder's once the label changed.
    Creating {
        dialog: usize,
        step: CreateStep,
        deadline: Deadline,
        opened_from: Option<String>,
    },
    Battle {
        driver: Driver,
    },
    /// `observers_opened` once a host that opens its observer slots asked for the closed ones; `slots` is the
    /// slot types the lobby last showed and since when they and an enabled start button stand.
    Lobby {
        dialog: usize,
        entered: Instant,
        step: LobbyStep,
        deadline: Deadline,
        observers_opened: bool,
        slots: (Vec<u8>, Instant),
    },
    BackingOut,
}

impl Phase {
    pub(crate) fn kind(&self) -> Kind {
        match self {
            Self::Begin => Kind::Begin,
            Self::Walking => Kind::Walking,
            Self::ToMainMenu => Kind::ToMainMenu,
            Self::Listing { list, .. } => Kind::Listing(*list),
            Self::Connecting { dialog, answered } => Kind::Connecting(*dialog, *answered),
            Self::Leaving { screen } => Kind::Leaving(*screen),
            Self::Creating { dialog, .. } => Kind::Creating(*dialog),
            Self::Battle { .. } => Kind::Battle,
            Self::Lobby { dialog, .. } => Kind::Lobby(*dialog),
            Self::BackingOut => Kind::BackingOut,
        }
    }

    pub(crate) fn enter(kind: Kind, instance: usize, now: Instant) -> Option<Self> {
        Some(match kind {
            Kind::Begin => Self::Begin,
            Kind::Walking => Self::Walking,
            Kind::ToMainMenu => Self::ToMainMenu,
            Kind::Listing(list) => Self::Listing { list, wait: Deadline::start(rule::join_wait(instance), now) },
            Kind::Connecting(dialog, answered) => Self::Connecting { dialog, answered },
            Kind::Leaving(screen) => Self::Leaving { screen },
            Kind::Creating(dialog) => {
                Self::Creating { dialog, step: CreateStep::Climb, deadline: Deadline::now(rule::SINGLE_SLOTS, now), opened_from: None }
            }
            Kind::Battle => return None,
            Kind::Lobby(dialog) => {
                let deadline = Deadline::now(rule::RACE, now);
                Self::Lobby { dialog, entered: now, step: LobbyStep::Race, deadline, observers_opened: false, slots: (Vec::new(), now) }
            }
            Kind::BackingOut => Self::BackingOut,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_start_with_their_screen() {
        let now = Instant::now();
        for kind in [
            Kind::Begin,
            Kind::Walking,
            Kind::ToMainMenu,
            Kind::Listing(1),
            Kind::Connecting(5, true),
            Kind::Leaving(2),
            Kind::Creating(3),
            Kind::Lobby(4),
            Kind::BackingOut,
        ] {
            assert_eq!(Phase::enter(kind, 0, now).map(|phase| phase.kind()), Some(kind));
        }
        assert!(Phase::enter(Kind::Battle, 0, now).is_none());
    }
}
