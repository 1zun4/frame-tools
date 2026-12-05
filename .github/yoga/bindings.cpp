#include <cstdarg>
#include <cstdio>
#include <yoga/Yoga.h>

typedef void (*YGBindingsLogger)(YGLogLevel level, const char* message);

static YGBindingsLogger logger;

/// @agent claude-opus-5-5
extern "C" YG_EXPORT int YGLoggerWrapper(
    YGConfigConstRef, YGNodeConstRef, YGLogLevel level, const char* format, va_list args) {
  if (!logger) {
    return 0;
  }
  char buffer[1024];
  vsnprintf(buffer, sizeof(buffer), format, args);
  logger(level, buffer);
  return 0;
}

/// @agent claude-opus-5-5
extern "C" YG_EXPORT void YGBindingsConfigSetLogger(YGConfigRef config, YGBindingsLogger newLogger) {
  logger = newLogger;
  YGConfigSetLogger(config, newLogger ? YGLoggerWrapper : nullptr);
}
