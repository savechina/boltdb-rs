/*
 * libFuzzer resolves optional sanitizer hooks through dlsym(RTLD_DEFAULT, ...)
 * on Apple platforms and through weak symbols elsewhere. A `--sanitizer none`
 * build links no sanitizer runtime, so libFuzzer otherwise prints
 * "Failed to find function __sanitizer_*" warnings at startup.
 *
 * These weak no-op definitions keep the output clean while remaining
 * overridable: a real ASan/LSan runtime provides strong definitions that take
 * precedence. They intentionally do not change crash handling; libFuzzer
 * already has rudimentary signal handlers when no sanitizer is present.
 */
__attribute__((weak)) int __sanitizer_acquire_crash_state(void) {
  return 1;
}

__attribute__((weak)) void __sanitizer_print_stack_trace(void) {}

__attribute__((weak)) void __sanitizer_set_death_callback(void (*cb)(void)) {
  (void)cb;
}
