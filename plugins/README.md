# Make an OneLobby plugin

A plugin is a folder with two files, packed as a `.zip`. People add it under **Plugins > Add a plugin**.

`plugin.json` says what it is. The id may only have small letters, numbers and dashes.

```json
{ "id": "my-plugin", "name": "My plugin", "about": "What it does, in one line.", "author": "You" }
```

`main.rhai` is a script in [Rhai](https://rhai.rs/book/), a small and simple language.

```js
fn page() {
    [title("Hello"), text(`You have ${games().len()} games.`), button("Say hi", "hi")]
}
fn click(action) { say("Hi!"); }
```

## Functions OneLobby calls

| Function | When |
|---|---|
| `page()` | Your page is shown. Give back a list of the things below. |
| `click(action)` | Someone pressed one of your buttons. |
| `started(name)` | A game started. |
| `stopped(name, minutes)` | A game stopped. |
| `minute()` | About once a minute. |

Only `page()` is needed.

## Things for your page

`title("text")`, `text("text")`, `meter("label", "value", percent)`, `button("label", "action")`, and `game(id, "note")`, which shows a game with a Play button.

## What you can use

| Function | What it does |
|---|---|
| `games()` | The library. Each game has `id`, `name`, `store`, `minutes`, `played` (Unix seconds), `size` (bytes) and `favorite`. |
| `playing()` | The name of the game running now, or `""`. |
| `load("key")`, `save("key", value)` | Remembers things for your plugin. `load` gives `()` when there's nothing. |
| `say("text")`, `alert("text")` | Shows a message. `alert` also makes a sound. |
| `play(id)` | Starts a game. Only works inside `click`. |
| `now()`, `hours(minutes)` | The time in Unix seconds, and minutes as readable text. |

Plugins can't use files, the internet or other programs, and are stopped if they take longer than half a second.

## Themes

A theme needs no script, only two colours in `plugin.json`. The background has to be dark.

```json
{ "id": "theme-mint", "name": "Mint", "about": "Fresh.", "theme": { "background": "#10201C", "accent": "#4FE0B0" } }
```

The built-in plugins are in this folder as examples. Each `.json` is a `plugin.json`, and the `.rhai` beside it is its `main.rhai`.
