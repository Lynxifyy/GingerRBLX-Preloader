// Mirror of the Rust `ginger_preloader` C ABI. Keep field order/types in sync
// with native/ginger_preloader/src/abi.rs — they are read/written across the
// boundary by value.
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ginger_queue ginger_queue;
typedef struct ginger_ctx ginger_ctx;

typedef struct ginger_host_ops {
    void* user;
    void (*apply_quality)(void* user, const char* key, double value);
    void (*log)(void* user, int level, const char* msg);
    int (*inject_payload)(void* user, const char* path);
} ginger_host_ops;

typedef struct ginger_stats {
    uint32_t tasks;
    uint64_t ticks;
    uint64_t frames;
    double frame_ms;
    double p95_ms;
    double fps;
    float resolution_scale;
    uint32_t fps_cap;
    uint32_t quality_tier;
    int32_t thermal;
    uint32_t modules_enabled;
    uint64_t errors;
    double budget_ms;
} ginger_stats;

uint32_t ginger_abi_version(void);

ginger_queue* ginger_queue_new(void);
void ginger_queue_free(ginger_queue* q);
void ginger_queue_run_script(ginger_queue* q, const char* name, const char* src, size_t len);
void ginger_queue_set_module(ginger_queue* q, const char* id, int enabled);
void ginger_queue_load_module(ginger_queue* q, const char* manifest, const char* src, size_t len);
void ginger_queue_unload_module(ginger_queue* q, const char* id);
void ginger_queue_reload(ginger_queue* q);
void ginger_queue_target_fps(ginger_queue* q, uint32_t fps);
void ginger_queue_setting(ginger_queue* q, const char* key, double value);
void ginger_queue_inject(ginger_queue* q, const char* path);

ginger_ctx* ginger_create(ginger_queue* q, const ginger_host_ops* ops);
void ginger_destroy(ginger_ctx* ctx);
int ginger_tick(ginger_ctx* ctx, double dt);
void ginger_report_frame(ginger_ctx* ctx, double frame_ms, int thermal);
void ginger_set_thermal(ginger_ctx* ctx, int thermal);
ginger_stats ginger_get_stats(const ginger_ctx* ctx);
size_t ginger_copy_log(const ginger_ctx* ctx, char* buf, size_t len);
size_t ginger_copy_modules(const ginger_ctx* ctx, char* buf, size_t len);
size_t ginger_copy_frames(const ginger_ctx* ctx, float* buf, size_t len);
double ginger_uptime(const ginger_ctx* ctx);

#ifdef __cplusplus
}
#endif
