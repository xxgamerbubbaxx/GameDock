// Games with less than two hours, the least played first.

fn page() {
    let few = games().filter(|g| g.minutes < 120);
    if few.is_empty() {
        return [title("Barely played"), text("You've given every game at least two hours. Well done!")];
    }
    few.sort(|a, b| a.minutes - b.minutes);
    let out = [title("Barely played"), text("You've spent less than two hours in these.")];
    for g in few.extract(0, 40) {
        out.push(game(g.id, if g.minutes == 0 { "Not played yet" } else { hours(g.minutes) }));
    }
    out
}
