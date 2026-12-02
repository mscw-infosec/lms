import type { components } from "@/api/schema/schema";
import { http } from "./http";

export type YaContestAccount = components["schemas"]["YaContestAccountDTO"];

export type YaContestAccountAdmin =
	components["schemas"]["YaContestAccountAdminDTO"];

export type YaContestAccountsPage =
	components["schemas"]["YaContestAccountsPageDTO"];

export type ImportYaContestAccountsResponse =
	components["schemas"]["ImportYaContestAccountsResponseDTO"];

export interface ListContestAccountsParams {
	limit: number;
	offset: number;
	/** true - only assigned, false - only free, undefined - all */
	assigned?: boolean;
	search?: string;
}

/**
 * Returns the internal Yandex Contest credentials of the caller, assigning a
 * free one from the pool on the first request (admin only manages the pool).
 */
export async function getMyContestAccount(): Promise<YaContestAccount> {
	return http<YaContestAccount>("/api/yacontest/account", { withAuth: true });
}

/** List the account pool with optional search and assigned/free filter (admin only). */
export async function listContestAccounts(
	params: ListContestAccountsParams,
): Promise<YaContestAccountsPage> {
	const query = new URLSearchParams({
		limit: String(params.limit),
		offset: String(params.offset),
	});
	if (params.assigned !== undefined)
		query.set("assigned", params.assigned ? "true" : "false");
	if (params.search?.trim()) query.set("search", params.search.trim());
	return http<YaContestAccountsPage>(`/api/yacontest/accounts?${query}`, {
		withAuth: true,
	});
}

/**
 * Import a batch of internal logins/passwords from the raw Yandex Contest
 * export (admin only). Existing logins get their password updated.
 */
export async function importContestAccounts(
	content: string,
): Promise<ImportYaContestAccountsResponse> {
	return http<ImportYaContestAccountsResponse>(
		"/api/yacontest/accounts/import",
		{
			method: "POST",
			withAuth: true,
			body: JSON.stringify({ content }),
		},
	);
}

/** Hand an account to a user (admin only). */
export async function assignContestAccount(
	login: string,
	userId: string,
): Promise<void> {
	await http<void>(
		`/api/yacontest/accounts/${encodeURIComponent(login)}/assignment`,
		{
			method: "PUT",
			withAuth: true,
			body: JSON.stringify({ user_id: userId }),
		},
	);
}

/** Return an account to the free pool (admin only). */
export async function unassignContestAccount(login: string): Promise<void> {
	await http<void>(
		`/api/yacontest/accounts/${encodeURIComponent(login)}/assignment`,
		{
			method: "DELETE",
			withAuth: true,
		},
	);
}
