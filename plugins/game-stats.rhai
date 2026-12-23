// Totals and rankings from your library.

fn page() {
    let all = games();
    if all.is_empty() {
        return [title("Game stats"), text("There are no games to count yet.")];
    }
    let total = 0;
    let stores = #{};
    for g in all {
        total += g.minutes;
        let before = if g.store in stores { stores[g.store] } else { 0 };
        stores[g.store] = before + g.minutes;
    }
    let out = [
        title("Your play time"),
        text(`You've played for ${hours(total)} across ${all.len()} games.`),
        title("Most played"),
    ];
    all.sort(|a, b| b.minutes - a.minutes);
    let most = all[0].minutes;
    for g in all.extract(0, 10) {
        if g.minutes > 0 {
            out.push(meter(g.name, hours(g.minutes), g.minutes * 100 / most));
        }
    }
    if total > 0 {
        out.push(title("By store"));
        for name in stores.keys() {
            out.push(meter(name, hours(stores[name]), stores[name] * 100 / total));
        }
    }
    out
}
