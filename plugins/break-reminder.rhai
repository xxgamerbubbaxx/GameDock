// Reminds you once every time the limit is reached.

fn limit() { let l = load("limit"); if l == () { 90 } else { l } }

fn started(name) {
    save("since", now());
    save("reminded", 0);
}

fn stopped(name, minutes) { save("since", ()); }

fn minute() {
    let since = load("since");
    if since == () || playing() == "" { return; }
    let minutes = (now() - since) / 60;
    let times = minutes / limit();
    if times > load("reminded") {
        save("reminded", times);
        alert(`You've been playing ${playing()} for ${hours(minutes)}. Time for a break?`);
    }
}

fn page() {
    let out = [
        title("Break reminder"),
        text(`You get a reminder after every ${hours(limit())} of playing. GameDock has to stay open for this.`),
    ];
    if playing() != "" && load("since") != () {
        out.push(text(`You've been playing ${playing()} for ${hours((now() - load("since")) / 60)}.`));
    }
    out.push(title("Remind me after"));
    for m in [30, 60, 90, 120, 180] {
        out.push(button(hours(m), `${m}`));
    }
    out
}

fn click(action) {
    save("limit", parse_int(action));
    save("reminded", 0);
}
