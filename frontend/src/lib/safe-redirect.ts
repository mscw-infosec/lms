/**
 * Reduces an untrusted redirect target to a path on this site. Everything else
 * (other hosts, `javascript:` and similar schemes) becomes `fallback`.
 */
export function safeInternalPath(
	target: string | null | undefined,
	fallback = "/",
): string {
	if (!target) return fallback;
	try {
		const url = new URL(target, window.location.origin);
		if (url.origin !== window.location.origin) return fallback;
		const path = `${url.pathname}${url.search}${url.hash}`;
		// "/.//evil.com" normalises to "//evil.com", which is another host again
		return path.startsWith("//") ? fallback : path;
	} catch {
		return fallback;
	}
}

/**
 * Whether the browser may be sent to an application's callback: http(s) or a
 * native app scheme such as `com.example.app:`. Rules out schemes that would run
 * code on this page.
 */
export function isSafeCallbackUrl(target: string): boolean {
	try {
		const { protocol } = new URL(target);
		return (
			protocol === "https:" || protocol === "http:" || protocol.includes(".")
		);
	} catch {
		return false;
	}
}
