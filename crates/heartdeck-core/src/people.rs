//! Several people at once: the user and everybody whose sensor is shown next to theirs.

use serde::Serialize;

use crate::{
    engine::{Extra, Member},
    settings::{Language, Settings, Source, COLORS},
    sim::Scenario,
    state::{HrState, Status},
    zones::MaxHr,
};

/// One person on the big screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Person {
    /// What the user calls the sensor. Empty if it has no such name: the name of the sensor itself
    /// is not for other screens.
    pub name: String,
    /// Number of a color in `ui/people.js`.
    pub color: u8,
    pub status: Status,
    pub bpm: Option<u16>,
    pub zone: Option<u8>,
    pub percent: Option<u16>,
}

/// The pretend friends of the demo, after the user.
const FRIENDS: [(&str, Scenario); 3] = [
    ("demo-1", Scenario::Rest),
    ("demo-2", Scenario::Spike),
    ("demo-3", Scenario::Tour),
];

fn demo(settings: &Settings) -> bool {
    let friends = Scenario::Friends;
    settings.source == Some(Source::Simulator { scenario: friends })
}

/// Sensors that have to run next to the main one.
pub fn extras(settings: &Settings) -> Vec<Extra> {
    let own = settings.max_hr.bpm();
    if demo(settings) {
        let friend = |(id, scenario): (&str, Scenario)| Extra {
            id: id.into(),
            source: Source::Simulator { scenario },
            max_hr: own,
        };
        return FRIENDS.map(friend).into();
    }
    // Real people do not mix with a pretend one.
    if matches!(settings.source, Some(Source::Simulator { .. })) {
        return Vec::new();
    }
    let used = |id: &str| matches!(&settings.source, Some(Source::Bluetooth { id: main, .. }) if main == id);
    let others = settings.devices.iter();
    others
        .filter(|device| device.together && !used(&device.id))
        .map(|device| Extra {
            id: device.id.clone(),
            source: Source::Bluetooth {
                id: device.id.clone(),
                name: device.name.clone(),
            },
            max_hr: device.age.map_or(own, |age| MaxHr::Age { age }.bpm()),
        })
        .collect()
}

/// Everybody, the user first. Empty if there is nobody else.
pub fn all(
    settings: &Settings,
    main: &HrState,
    members: &[Member],
    language: Language,
) -> Vec<Person> {
    if members.is_empty() {
        return Vec::new();
    }
    let names = match (demo(settings), language) {
        (false, _) => None,
        (true, Language::Ru) => Some(["Ты", "Аня", "Макс", "Лена"]),
        (true, Language::En) => Some(["You", "Ann", "Max", "Lena"]),
    };
    let device = |id: &str| settings.devices.iter().find(|d| d.id == id);
    let mut shown: Vec<(Option<&str>, &HrState)> = Vec::new();
    match &settings.source {
        Some(Source::Bluetooth { id, .. }) => shown.push((Some(id), main)),
        Some(Source::Simulator { .. }) => shown.push((None, main)),
        None => {}
    }
    shown.extend(members.iter().map(|m| (Some(m.id.as_str()), &m.heart)));

    let chosen = |id: Option<&str>| id.and_then(device).and_then(|d| d.color);
    let mut free: Vec<u8> = (0..COLORS)
        .filter(|color| !shown.iter().any(|(id, _)| chosen(*id) == Some(*color)))
        .collect();
    let mut person = |(i, (id, heart)): (usize, &(Option<&str>, &HrState))| {
        let next = |free: &mut Vec<u8>| match free.is_empty() {
            true => i as u8 % COLORS,
            false => free.remove(0),
        };
        let alias = || id.and_then(device).map_or("", |d| &d.alias);
        let name = names.and_then(|names| names.get(i).copied());
        Person {
            name: name.unwrap_or_else(alias).into(),
            color: chosen(*id).unwrap_or_else(|| next(&mut free)),
            status: heart.status,
            bpm: heart.bpm,
            zone: heart.zone,
            percent: heart.percent,
        }
    };
    shown.iter().enumerate().map(&mut person).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Device;

    fn device(id: &str, alias: &str, together: bool, color: Option<u8>) -> Device {
        Device {
            id: id.into(),
            name: format!("HRM {id}"),
            alias: alias.into(),
            kind: None,
            together,
            color,
            age: None,
        }
    }

    fn settings() -> Settings {
        let mut old = device("c", "Grandpa", true, None);
        old.age = Some(70);
        Settings {
            source: Some(Source::Bluetooth {
                id: "a".into(),
                name: "HRM a".into(),
            }),
            devices: vec![
                // The main sensor is not run twice.
                device("a", "", true, None),
                device("b", "Ann", true, Some(0)),
                old,
                device("d", "At home", false, None),
            ],
            ..Settings::default()
        }
    }

    fn members(extras: &[Extra]) -> Vec<Member> {
        let member = |extra: &Extra| Member {
            id: extra.id.clone(),
            heart: HrState::default(),
        };
        extras.iter().map(member).collect()
    }

    #[test]
    fn only_chosen_sensors_run_and_everybody_has_their_own_maximum() {
        let found: Vec<_> = extras(&settings())
            .into_iter()
            .map(|extra| (extra.id, extra.max_hr))
            .collect();
        assert_eq!(found, [("b".to_string(), 187), ("c".to_string(), 159)]);
    }

    #[test]
    fn everybody_has_a_color_of_their_own_and_no_name_of_a_sensor_gets_out() {
        let settings = settings();
        let members = members(&extras(&settings));
        let people = all(&settings, &HrState::default(), &members, Language::En);
        let shown: Vec<_> = people.iter().map(|p| (p.name.as_str(), p.color)).collect();
        assert_eq!(shown, [("", 1), ("Ann", 0), ("Grandpa", 2)]);
        // Alone there is no group.
        assert_eq!(all(&settings, &HrState::default(), &[], Language::En), []);
    }

    #[test]
    fn the_demo_has_four_people() {
        let mut settings = settings();
        settings.source = Some(Source::Simulator {
            scenario: Scenario::Friends,
        });
        let members = members(&extras(&settings));
        let people = all(&settings, &HrState::default(), &members, Language::En);
        let names: Vec<_> = people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["You", "Ann", "Max", "Lena"]);
        let mut colors: Vec<_> = people.iter().map(|p| p.color).collect();
        colors.dedup();
        assert_eq!(colors.len(), 4);
    }
}
