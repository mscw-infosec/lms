/**
 * Run `build` or `dev` with `SKIP_ENV_VALIDATION` to skip env validation. This is especially useful
 * for Docker builds.
 */
import "./src/env.js";

/** @type {import("next").NextConfig} */
const config = {
	output: "standalone",
	reactStrictMode: true,
	trailingSlash: false,
	poweredByHeader: false,
	headers: async () => [
		{
			source: "/:path*",
			headers: [
				// nobody may frame the site: the SSO consent screen is one click away
				// from handing the account over
				{
					key: "Content-Security-Policy",
					value: "frame-ancestors 'none'; base-uri 'self'; object-src 'none'",
				},
				{ key: "X-Frame-Options", value: "DENY" },
				{ key: "X-Content-Type-Options", value: "nosniff" },
				// password reset and verification links carry tokens in the URL
				{ key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
			],
		},
	],
};

export default config;
