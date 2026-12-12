//! The start page's greeting: by the time of day (morning, afternoon, evening, night, the small
//! hours) and, with `home.greeting_variety`, by the weekday, the first visit of the day, very
//! early hours and a few holidays. The choice depends only on the date, the hour and whether
//! this is the day's first visit, so it never changes while the page is looked at.

use axion_i18n::{tr, tr_fmt};

/// What the greeting is chosen from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GreetingFacts {
    pub year: i16,
    /// 1-12.
    pub month: u8,
    /// 1-31.
    pub day: u8,
    /// 0-23.
    pub hour: u32,
    /// 1 (Monday) to 7 (Sunday).
    pub weekday: u8,
    /// The start page is shown for the first time today.
    pub first_visit: bool,
    /// `home.greeting_variety`.
    pub variety: bool,
}

/// One greeting, without the name: [`Greeting::text`] puts it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Greeting {
    Morning,
    Afternoon,
    Evening,
    Night,
    /// 2-5 h.
    StillUp,
    UpEarly,
    HappyMonday,
    HappyFriday,
    Weekend,
    Sunday,
    WelcomeBack,
    Hello,
    NiceToSeeYou,
    NiceEvening,
    WorkingLate,
    CantSleep,
    NewYear,
    NewYearsEve,
    Christmas,
}

/// The part of the day an hour belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Period {
    /// 2-5 h.
    Small,
    /// 5-12 h.
    Morning,
    /// 12-18 h.
    Afternoon,
    /// 18-22 h.
    Evening,
    /// 22-2 h.
    Night,
}

fn period(hour: u32) -> Period {
    match hour % 24 {
        2..5 => Period::Small,
        5..12 => Period::Morning,
        12..18 => Period::Afternoon,
        18..22 => Period::Evening,
        _ => Period::Night,
    }
}

/// The greeting for `facts`.
pub fn choose(facts: &GreetingFacts) -> Greeting {
    let period = period(facts.hour);
    let base = match period {
        Period::Small => Greeting::StillUp,
        Period::Morning => Greeting::Morning,
        Period::Afternoon => Greeting::Afternoon,
        Period::Evening => Greeting::Evening,
        Period::Night => Greeting::Night,
    };
    if !facts.variety {
        return base;
    }
    if let Some(holiday) = holiday(facts) {
        return holiday;
    }
    let (weekday, hour) = (facts.weekday, facts.hour % 24);
    let weekend = weekday >= 6;
    let mut pool = vec![base];
    match period {
        Period::Small => pool.push(Greeting::CantSleep),
        Period::Morning if hour < 7 => {
            pool = vec![Greeting::UpEarly];
        }
        Period::Morning | Period::Afternoon => {
            if facts.first_visit {
                // The day's first visit gets the plain greeting of its time.
                return base;
            }
            if period == Period::Afternoon {
                pool.extend([Greeting::Hello, Greeting::NiceToSeeYou]);
            }
            match weekday {
                1 if period == Period::Morning => pool.push(Greeting::HappyMonday),
                5 => pool.push(Greeting::HappyFriday),
                6 => pool.push(Greeting::Weekend),
                7 => pool.extend([Greeting::Weekend, Greeting::Sunday]),
                _ => {}
            }
            pool.push(Greeting::WelcomeBack);
        }
        Period::Evening => {
            if facts.first_visit {
                return base;
            }
            pool.push(Greeting::NiceEvening);
            if weekday == 5 {
                pool.push(Greeting::Weekend);
            }
            pool.push(Greeting::WelcomeBack);
        }
        Period::Night => {
            // Before a working day (Sunday to Thursday nights, and past midnight Monday to
            // Friday).
            let workday_next = if hour >= 22 { weekday <= 4 || weekday == 7 } else { !weekend };
            if workday_next {
                pool.push(Greeting::WorkingLate);
            }
        }
    }
    pool[pick(facts, pool.len())]
}

/// New Year's Day, New Year's Eve from noon, Christmas Eve from 2 pm and the two Christmas days.
fn holiday(facts: &GreetingFacts) -> Option<Greeting> {
    match (facts.month, facts.day) {
        (1, 1) => Some(Greeting::NewYear),
        (12, 31) if facts.hour >= 12 => Some(Greeting::NewYearsEve),
        (12, 24) if facts.hour >= 14 => Some(Greeting::Christmas),
        (12, 25 | 26) => Some(Greeting::Christmas),
        _ => None,
    }
}

/// A stable index below `n` from the date and the hour (FNV-1a).
fn pick(facts: &GreetingFacts, n: usize) -> usize {
    let mut hash: u32 = 2_166_136_261;
    let bytes = [
        (facts.year as u16).to_le_bytes()[0],
        (facts.year as u16).to_le_bytes()[1],
        facts.month,
        facts.day,
        (facts.hour % 24) as u8,
    ];
    for b in bytes {
        hash = (hash ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    (hash % n.max(1) as u32) as usize
}

impl Greeting {
    /// Every greeting.
    #[cfg(test)]
    pub const ALL: [Greeting; 19] = [
        Greeting::Morning,
        Greeting::Afternoon,
        Greeting::Evening,
        Greeting::Night,
        Greeting::StillUp,
        Greeting::UpEarly,
        Greeting::HappyMonday,
        Greeting::HappyFriday,
        Greeting::Weekend,
        Greeting::Sunday,
        Greeting::WelcomeBack,
        Greeting::Hello,
        Greeting::NiceToSeeYou,
        Greeting::NiceEvening,
        Greeting::WorkingLate,
        Greeting::CantSleep,
        Greeting::NewYear,
        Greeting::NewYearsEve,
        Greeting::Christmas,
    ];

    /// The greeting in the UI language, with `name` when there is one.
    pub fn text(self, name: &str) -> String {
        if name.is_empty() {
            return self.plain().to_owned();
        }
        match self {
            Greeting::Morning => tr_fmt!("Good morning, {name}", name = name),
            Greeting::Afternoon => tr_fmt!("Good afternoon, {name}", name = name),
            Greeting::Evening => tr_fmt!("Good evening, {name}", name = name),
            Greeting::Night => tr_fmt!("Good night, {name}", name = name),
            Greeting::StillUp => tr_fmt!("Still up, {name}?", name = name),
            Greeting::UpEarly => tr_fmt!("You're up early, {name}", name = name),
            Greeting::HappyMonday => tr_fmt!("Happy Monday, {name}", name = name),
            Greeting::HappyFriday => tr_fmt!("Happy Friday, {name}", name = name),
            Greeting::Weekend => tr_fmt!("Enjoy your weekend, {name}", name = name),
            Greeting::Sunday => tr_fmt!("Have a lovely Sunday, {name}", name = name),
            Greeting::WelcomeBack => tr_fmt!("Welcome back, {name}", name = name),
            Greeting::Hello => tr_fmt!("Hello, {name}", name = name),
            Greeting::NiceToSeeYou => tr_fmt!("Nice to see you, {name}", name = name),
            Greeting::NiceEvening => tr_fmt!("Have a nice evening, {name}", name = name),
            Greeting::WorkingLate => tr_fmt!("Working late, {name}?", name = name),
            Greeting::CantSleep => tr_fmt!("Can't sleep, {name}?", name = name),
            Greeting::NewYear => tr_fmt!("Happy New Year, {name}", name = name),
            Greeting::NewYearsEve => tr_fmt!("Happy New Year's Eve, {name}", name = name),
            Greeting::Christmas => tr_fmt!("Merry Christmas, {name}", name = name),
        }
    }

    /// The greeting without a name.
    fn plain(self) -> &'static str {
        match self {
            Greeting::Morning => tr("Good morning"),
            Greeting::Afternoon => tr("Good afternoon"),
            Greeting::Evening => tr("Good evening"),
            Greeting::Night => tr("Good night"),
            Greeting::StillUp => tr("Still up?"),
            Greeting::UpEarly => tr("You're up early"),
            Greeting::HappyMonday => tr("Happy Monday"),
            Greeting::HappyFriday => tr("Happy Friday"),
            Greeting::Weekend => tr("Enjoy your weekend"),
            Greeting::Sunday => tr("Have a lovely Sunday"),
            Greeting::WelcomeBack => tr("Welcome back"),
            Greeting::Hello => tr("Hello"),
            Greeting::NiceToSeeYou => tr("Nice to see you"),
            Greeting::NiceEvening => tr("Have a nice evening"),
            Greeting::WorkingLate => tr("Working late?"),
            Greeting::CantSleep => tr("Can't sleep?"),
            Greeting::NewYear => tr("Happy New Year"),
            Greeting::NewYearsEve => tr("Happy New Year's Eve"),
            Greeting::Christmas => tr("Merry Christmas"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thursday 2026-12-10 (an ordinary weekday) at `hour`.
    fn at(hour: u32) -> GreetingFacts {
        GreetingFacts { year: 2026, month: 12, day: 10, hour, weekday: 4, first_visit: false, variety: true }
    }

    #[test]
    fn plain_greetings_follow_the_time_of_day() {
        let plain = |hour| choose(&GreetingFacts { variety: false, ..at(hour) });
        assert_eq!(plain(5), Greeting::Morning);
        assert_eq!(plain(11), Greeting::Morning);
        assert_eq!(plain(12), Greeting::Afternoon);
        assert_eq!(plain(17), Greeting::Afternoon);
        assert_eq!(plain(18), Greeting::Evening);
        assert_eq!(plain(21), Greeting::Evening);
        assert_eq!(plain(22), Greeting::Night);
        assert_eq!(plain(1), Greeting::Night);
        assert_eq!(plain(2), Greeting::StillUp);
        assert_eq!(plain(4), Greeting::StillUp);
    }

    #[test]
    fn variety_stays_within_the_time_of_day() {
        use Greeting::*;
        for day in 1..=28u8 {
            for weekday in 1..=7u8 {
                for hour in 0..24 {
                    for first_visit in [false, true] {
                        let f = GreetingFacts { day, weekday, first_visit, month: 3, ..at(hour) };
                        let g = choose(&f);
                        let ok = match hour {
                            2..5 => matches!(g, StillUp | CantSleep),
                            5..7 => g == UpEarly,
                            7..12 => matches!(
                                g,
                                Morning | HappyMonday | HappyFriday | Weekend | Sunday | WelcomeBack
                            ),
                            12..18 => matches!(
                                g,
                                Afternoon
                                    | Hello
                                    | NiceToSeeYou
                                    | HappyFriday
                                    | Weekend
                                    | Sunday
                                    | WelcomeBack
                            ),
                            18..22 => matches!(g, Evening | NiceEvening | Weekend | WelcomeBack),
                            _ => matches!(g, Night | WorkingLate),
                        };
                        assert!(ok, "{hour} h, weekday {weekday}: {g:?}");
                        // A Monday greeting only on Mondays, weekend ones only near the weekend.
                        if g == HappyMonday {
                            assert_eq!(weekday, 1);
                        }
                        if g == HappyFriday {
                            assert_eq!(weekday, 5);
                        }
                        if g == Sunday {
                            assert_eq!(weekday, 7);
                        }
                        if g == Weekend {
                            assert!(weekday >= 5, "{weekday}");
                        }
                        if g == WelcomeBack {
                            assert!(!first_visit);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_first_visit_gets_the_plain_greeting() {
        for hour in 7..22 {
            let f = GreetingFacts { first_visit: true, ..at(hour) };
            let plain = choose(&GreetingFacts { variety: false, ..f });
            assert_eq!(choose(&f), plain, "{hour} h");
        }
    }

    #[test]
    fn the_greeting_holds_for_the_hour_and_varies_over_days() {
        let f = at(15);
        assert_eq!(choose(&f), choose(&f));
        let seen: std::collections::HashSet<Greeting> = (1..=28u8)
            .flat_map(|day| (12..18).map(move |hour| GreetingFacts { day, hour, ..at(hour) }))
            .map(|f| choose(&f))
            .collect();
        assert!(seen.len() >= 3, "{seen:?}");
    }

    #[test]
    fn weekend_and_weekday_greetings() {
        // Some afternoon of a Saturday says "Enjoy your weekend"; none on a Tuesday does.
        let saturday = (1..=28u8)
            .flat_map(|day| (12..18).map(move |hour| GreetingFacts { day, hour, weekday: 6, ..at(hour) }));
        assert!(saturday.map(|f| choose(&f)).any(|g| g == Greeting::Weekend));
        let tuesday = (1..=28u8)
            .flat_map(|day| (7..22).map(move |hour| GreetingFacts { day, hour, weekday: 2, ..at(hour) }));
        assert!(tuesday.map(|f| choose(&f)).all(|g| g != Greeting::Weekend));
        // Late on a Sunday (before work) can say "Working late?", late on a Friday cannot.
        let late = |weekday| {
            (1..=28u8).map(move |day| choose(&GreetingFacts { day, weekday, ..at(23) })).collect::<Vec<_>>()
        };
        assert!(late(7).contains(&Greeting::WorkingLate));
        assert!(!late(5).contains(&Greeting::WorkingLate));
    }

    #[test]
    fn holidays() {
        let on = |month, day, hour| choose(&GreetingFacts { month, day, ..at(hour) });
        assert_eq!(on(1, 1, 10), Greeting::NewYear);
        assert_eq!(on(12, 31, 20), Greeting::NewYearsEve);
        assert_ne!(on(12, 31, 9), Greeting::NewYearsEve);
        assert_eq!(on(12, 24, 18), Greeting::Christmas);
        assert_ne!(on(12, 24, 9), Greeting::Christmas);
        assert_eq!(on(12, 25, 9), Greeting::Christmas);
        // Without variety the holiday is just the time of day.
        assert_eq!(choose(&GreetingFacts { month: 1, day: 1, variety: false, ..at(10) }), Greeting::Morning);
    }

    #[test]
    fn texts_with_and_without_a_name() {
        assert_eq!(Greeting::Morning.text("Ada"), "Good morning, Ada");
        assert_eq!(Greeting::Morning.text(""), "Good morning");
        assert_eq!(Greeting::StillUp.text("Ada"), "Still up, Ada?");
        // 15-25 greetings, each with a text of its own.
        let texts: std::collections::HashSet<String> = Greeting::ALL.iter().map(|g| g.text("Ada")).collect();
        assert_eq!(texts.len(), Greeting::ALL.len());
        assert!((15..=25).contains(&Greeting::ALL.len()));
    }
}
