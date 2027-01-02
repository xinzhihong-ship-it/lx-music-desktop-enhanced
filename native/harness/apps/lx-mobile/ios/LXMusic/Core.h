// The player, written in Rust: see apps/lx-mobile/src/ios.rs.
// Texts are UTF-8. Those that come back belong to the caller, who gives them to `lx_free`. `!` at the
// beginning of an answer means that it did not work, and why.
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

char *lx_start(const char *data, const char *cache, const char *home, const char *music);
char *lx_act(const char *command);
char *lx_sound(bool on);
char *lx_state(uint32_t limit, bool fresh);
uint8_t *lx_cover(uint32_t *width, uint32_t *height);
void lx_free_cover(uint8_t *points, size_t size);
char *lx_browse(const char *list);
char *lx_play(const char *song);
void lx_folders(const char *all);
char *lx_say(const char *locale, const char *texts);
void lx_stop(void);
void lx_free(char *text);

// Local native video only. The callback must copy borrowed buffers before returning.
// A null source signals resolution failure; revoked also invalidates a delivered source.
typedef void (*LXVideoReply)(const char *session, const char *url, const uint8_t *key, size_t length, bool revoked);
bool lx_inline_pause_music(const char *session, bool browser);
bool lx_inline_available(const char *page);
bool lx_inline_open(const char *page, const char *session, const char *reference, bool protected_media, LXVideoReply reply);
bool lx_inline_allows(const char *session, const char *host);
void lx_inline_close(const char *session);
