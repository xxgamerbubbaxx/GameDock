// Writes down every session that lasted at least a minute.

fn stopped(name, minutes) {
    if minutes < 1 { return; }
    let list = load("list");
    if list == () { list = []; }
    list.insert(0, #{ name: name, minutes: minutes, when: now() });
    list.truncate(100);
    save("list", list);
}

fn ago(when) {
    let days = (now() - when) / 86400;
    switch days {
        0 => "in the last day",
        1 => "1 day ago",
        _ => `${days} days ago`,
    }
}

fn page() {
    let list = load("list");
    if list == () || list.is_empty() {
        return [title("Play journal"), text("Nothing written down yet. Play something while GameDock is open, and it shows up here when you stop.")];
    }
    let out = [title("Play journal")];
    for s in list {
        out.push(text(`${s.name}: ${hours(s.minutes)}, ${ago(s.when)}`));
    }
    out.push(button("Clear the journal", "clear"));
    out
}

fn click(action) { save("list", ()); }
