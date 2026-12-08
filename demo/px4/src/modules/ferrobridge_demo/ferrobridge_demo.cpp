// The PX4 command `ferrobridge_demo`. PX4 calls C++; the work is done in Rust (rust/src/lib.rs).

#include <px4_platform_common/log.h>
#include <px4_platform_common/px4_config.h>

#include <cstdint>
#include <cstring>

// Defined in Rust. `command`: 0 = check, 1 = geo, 2 = filter, 3 = templates. Returns 0 on success.
extern "C" int32_t ferrobridge_demo_run(int32_t command);

extern "C" __EXPORT int ferrobridge_demo_main(int argc, char *argv[])
{
	static constexpr const char *commands[] {"check", "geo", "filter", "templates"};

	for (int32_t i = 0; argc == 2 && i < 4; ++i) {
		if (strcmp(argv[1], commands[i]) == 0) {
			return ferrobridge_demo_run(i);
		}
	}

	PX4_INFO("usage: ferrobridge_demo check|geo|filter|templates");
	return 1;
}
