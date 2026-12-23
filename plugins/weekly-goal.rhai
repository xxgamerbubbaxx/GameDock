// Counts play time per week. A week starts on Monday.

fn week() { (now() + 3 * 86400) / 604800 }

fn goal() { let g = load("goal"); if g == () { 10 } else { g } }

fn played() { if load("week") == week() { load("minutes") } else { 0 } }

fn stopped(name, minutes) {
    let total = played() + minutes;
    save("week", week());
    save("minutes", total);
}

fn page() {
    let done = played();
    let out = [
        title("This week"),
        meter(`Goal: ${goal()} hours`, hours(done), done * 100 / (goal() * 60)),
        text(if done >= goal() * 60 { "You've reached your hours for this week." } else { `${hours(goal() * 60 - done)} left. Time counts when you close a game while GameDock is open.` }),
        title("Change the goal"),
    ];
    for h in [3, 5, 10, 15, 20, 30] {
        out.push(button(`${h} hours`, `${h}`));
    }
    out
}

fn click(action) { save("goal", parse_int(action)); }
