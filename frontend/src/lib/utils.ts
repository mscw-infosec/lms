import { type ClassValue, clsx } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
	return twMerge(clsx(inputs));
}

export function getCtfdDomain(): string {
	return "ctfd.infosec.moscow";
}

// Internal-users interface of Yandex Contest; LMS students get pre-created
// internal logins and sign in there (the public contest.yandex.ru interface
// is for personal Yandex ID accounts and does not know these users).
export function getYandexContestProblemUrl(
	contestId: number,
	problemAlias: string,
): string {
	return `https://int.contest.yandex.ru/contests/${contestId}/problems/${encodeURIComponent(problemAlias)}`;
}

/**
 * Extracts contest id and problem alias from a Yandex Contest link, e.g.
 * `https://int.contest.yandex.ru/contests/104965/problems/A` or
 * `https://contest.yandex.ru/contest/104965/problems/?id=A`. Accepts any of
 * the Yandex Contest hosts (contest / new / int / official.contest.yandex.ru)
 * in both the `/contest/` and `/contests/` path forms; links without a
 * problem part yield just the contest id.
 */
export function parseYandexContestUrl(
	value: string,
): { contestId: number; problemAlias: string | null } | null {
	let url: URL | null = null;
	try {
		url = new URL(value.trim());
	} catch {
		url = null;
	}
	if (
		url &&
		url.hostname !== "contest.yandex.ru" &&
		!url.hostname.endsWith(".contest.yandex.ru")
	) {
		return null;
	}
	const source = url ? `${url.pathname}${url.search}` : value.trim();
	const match = source.match(
		/\/contests?\/(\d+)(?:\/(?:enter\/)?problems?(?:\/([^/?#]+))?)?/,
	);
	const contestId = match?.[1] ? Number(match[1]) : Number.NaN;
	if (!Number.isFinite(contestId)) return null;
	let problemAlias = match?.[2] ? decodeURIComponent(match[2]) : null;
	if (!problemAlias) {
		const queryAlias = url?.searchParams.get("id");
		if (queryAlias) problemAlias = decodeURIComponent(queryAlias);
	}
	return { contestId, problemAlias };
}

/**
 * Extracts the `error` string from an API error body. `http()` serializes the
 * response body into the thrown Error's message (e.g. `{"error":"..."}`), so
 * this parses it back out; returns `null` when there is no such field.
 */
export function getApiErrorMessage(error: unknown): string | null {
	if (!(error instanceof Error)) return null;
	try {
		const parsed: unknown = JSON.parse(error.message);
		if (
			typeof parsed === "object" &&
			parsed !== null &&
			typeof (parsed as { error?: unknown }).error === "string"
		) {
			return (parsed as { error: string }).error;
		}
	} catch {
		// message is not a JSON body - fall through
	}
	return null;
}

/**
 * Parses a server timestamp into epoch milliseconds, always interpreting it as
 * UTC. The backend serializes `DateTime<Utc>` with a `Z`, but `new Date()` on a
 * timezone-less string (e.g. "2026-07-19T12:00:00") silently falls back to the
 * viewer's *local* time - which would make an exam deadline off by the viewer's
 * UTC offset (an eastern-timezone student's exam would end early). Appending a
 * `Z` when no offset is present guarantees UTC and is a no-op for the strings
 * the backend already sends. Returns `NaN` for unparseable input.
 */
export function parseServerDateMs(value: string | null | undefined): number {
	if (!value) return Number.NaN;
	const hasTimezone = /[zZ]$|[+-]\d{2}:?\d{2}$/.test(value.trim());
	return new Date(hasTimezone ? value : `${value}Z`).getTime();
}

export function getPointsPlural(amount: number): string {
	const lastDigit = amount % 10;
	const lastTwo = amount % 100;

	if (lastTwo >= 11 && lastTwo <= 14) {
		return "points_other";
	}

	switch (lastDigit) {
		case 1:
			return "points_one";
		case 2:
		case 3:
		case 4:
			return "points_few";
		default:
			return "points_other";
	}
}
