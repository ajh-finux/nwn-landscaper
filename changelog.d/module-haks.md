<!-- markdownlint-disable-file MD041 -->
- **Your module's haks from the editor.** On your own machine, **Area > Module haks…** in the editor sets the haks the Place
  and Scatter panels offer placeables from, and that exports bake and list, without `LANDSCAPER_HAKS`: type them, or fill the
  list from a module in your user folder's `modules` (or one you uploaded), in its order. The haks it can't find are named. The
  list is kept in `settings.json` and takes effect at once, no restart. New routes: `GET`/`POST /api/haks`,
  `GET /api/haks/modules` and `GET /api/haks/module` ([CONFIGURATION.md](../docs/CONFIGURATION.md#the-editors-haks)). A hak list
  with commas or new lines between its names now keeps a name's spaces (a module's hak may have them); without them, spaces
  still separate.
