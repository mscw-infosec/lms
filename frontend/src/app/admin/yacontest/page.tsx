"use client";

import { listAccounts } from "@/api/account";
import {
	type YaContestAccountAdmin,
	assignContestAccount,
	importContestAccounts,
	listContestAccounts,
	unassignContestAccount,
} from "@/api/yacontest";
import { AuthModal } from "@/components/auth-modal";
import { ConfirmDialog } from "@/components/common/confirm-dialog";
import { Header } from "@/components/header";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "@/components/ui/card";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@/components/ui/select";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "@/components/ui/table";
import { Textarea } from "@/components/ui/textarea";
import { toast } from "@/hooks/use-toast";
import { getApiErrorMessage, parseServerDateMs } from "@/lib/utils";
import { useUserStore } from "@/store/user";
import {
	keepPreviousData,
	useMutation,
	useQuery,
	useQueryClient,
} from "@tanstack/react-query";
import {
	Code2,
	Eye,
	EyeOff,
	FileUp,
	Loader2,
	Search,
	Unlink,
	UserPlus,
} from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import "@/lib/i18n";

const PAGE_SIZE = 50;

type AssignedFilter = "all" | "assigned" | "free";

export default function AdminYaContestPage() {
	const { t } = useTranslation("common");
	const { user } = useUserStore();
	const queryClient = useQueryClient();
	const [authModal, setAuthModal] = useState<"login" | "register" | null>(null);

	const isAdmin = user?.role === "Admin";

	const invalidate = () =>
		queryClient.invalidateQueries({ queryKey: ["yacontest-accounts"] });

	const [searchInput, setSearchInput] = useState("");
	const [search, setSearch] = useState("");
	const [offset, setOffset] = useState(0);
	const [assignedFilter, setAssignedFilter] = useState<AssignedFilter>("all");

	// Debounce the search box; reset to the first page on a new query.
	useEffect(() => {
		const id = setTimeout(() => {
			setSearch(searchInput);
			setOffset(0);
		}, 350);
		return () => clearTimeout(id);
	}, [searchInput]);

	const query = useQuery({
		queryKey: ["yacontest-accounts", offset, search, assignedFilter],
		queryFn: () =>
			listContestAccounts({
				limit: PAGE_SIZE,
				offset,
				assigned:
					assignedFilter === "all" ? undefined : assignedFilter === "assigned",
				search: search || undefined,
			}),
		enabled: isAdmin,
		placeholderData: keepPreviousData,
		retry: false,
	});

	// total/free describe the whole pool regardless of the active filters
	const accounts = query.data?.items ?? [];
	const matched = query.data?.matched ?? 0;
	const total = query.data?.total ?? 0;
	const free = query.data?.free ?? 0;
	const from = matched === 0 ? 0 : offset + 1;
	const to = Math.min(offset + PAGE_SIZE, matched);
	const hasPrev = offset > 0;
	const hasNext = offset + PAGE_SIZE < matched;

	const [importFile, setImportFile] = useState<File | null>(null);
	const [importText, setImportText] = useState("");

	const importMutation = useMutation({
		mutationFn: (content: string) => importContestAccounts(content),
		onSuccess: (res) => {
			setImportFile(null);
			setImportText("");
			void invalidate();
			toast({
				title: t("yacontest_import_done") || "Accounts imported",
				description:
					t("yacontest_import_result", {
						imported: res.imported,
						updated: res.updated,
						total: res.total,
						free: res.free,
					}) || `Added ${res.imported}, updated ${res.updated}.`,
			});
		},
		onError: (error) =>
			toast({
				title: t("yacontest_import_failed") || "Import failed",
				description:
					getApiErrorMessage(error) ?? String((error as Error)?.message ?? ""),
				variant: "destructive",
			}),
	});

	const onImportSubmit = async () => {
		let content = importText;
		if (importFile) {
			try {
				content = await importFile.text();
			} catch {
				toast({
					title: t("failed_operation") || "Operation failed",
					variant: "destructive",
				});
				return;
			}
		}
		if (!content.trim()) {
			toast({
				title:
					t("yacontest_import_empty") ||
					"Choose the accounts file or paste its content first",
				variant: "destructive",
			});
			return;
		}
		importMutation.mutate(content);
	};

	const [revealed, setRevealed] = useState<Record<string, boolean>>({});

	const [assignTarget, setAssignTarget] =
		useState<YaContestAccountAdmin | null>(null);
	const [userSearchInput, setUserSearchInput] = useState("");
	const [userSearch, setUserSearch] = useState("");

	useEffect(() => {
		const id = setTimeout(() => setUserSearch(userSearchInput), 350);
		return () => clearTimeout(id);
	}, [userSearchInput]);

	const usersQuery = useQuery({
		queryKey: ["yacontest-assign-users", userSearch],
		queryFn: () => listAccounts(10, 0, userSearch || undefined),
		enabled: isAdmin && assignTarget !== null,
		placeholderData: keepPreviousData,
		retry: false,
	});

	const closeAssignDialog = () => {
		setAssignTarget(null);
		setUserSearchInput("");
		setUserSearch("");
	};

	const showMutationError = (error: unknown) =>
		toast({
			title: t("failed_operation") || "Operation failed",
			description:
				getApiErrorMessage(error) ?? String((error as Error)?.message ?? ""),
			variant: "destructive",
		});

	const assignMutation = useMutation({
		mutationFn: ({ login, userId }: { login: string; userId: string }) =>
			assignContestAccount(login, userId),
		onSuccess: () => {
			closeAssignDialog();
			void invalidate();
			toast({ title: t("yacontest_assigned") || "Account assigned" });
		},
		onError: showMutationError,
	});

	const unassignMutation = useMutation({
		mutationFn: (login: string) => unassignContestAccount(login),
		onSuccess: () => {
			void invalidate();
			toast({ title: t("yacontest_unassigned") || "Account unassigned" });
		},
		onError: showMutationError,
	});

	if (!user) {
		return (
			<>
				<Header
					onLogin={() => setAuthModal("login")}
					onRegister={() => setAuthModal("register")}
				/>
				<div className="container mx-auto px-4 py-6 text-slate-300">
					{t("please_login_to_view_account") ||
						"Please log in to access this page."}
				</div>
				{authModal ? (
					<AuthModal type={authModal} onClose={() => setAuthModal(null)} />
				) : null}
			</>
		);
	}

	if (!isAdmin) {
		return (
			<>
				<Header
					onLogin={() => setAuthModal("login")}
					onRegister={() => setAuthModal("register")}
				/>
				<div className="container mx-auto px-4 py-6 text-slate-300">
					{t("not_authorized") || "You are not authorized to view this page."}
				</div>
			</>
		);
	}

	const stats = [
		{ label: t("yacontest_stats_total") || "Total", value: total },
		{ label: t("yacontest_stats_free") || "Free", value: free },
		{
			label: t("yacontest_stats_assigned") || "Assigned",
			value: Math.max(0, total - free),
		},
	];

	return (
		<>
			<Header
				onLogin={() => setAuthModal("login")}
				onRegister={() => setAuthModal("register")}
			/>
			<div className="container mx-auto space-y-6 px-4 py-6">
				<div>
					<h1 className="flex items-center gap-2 font-bold text-2xl text-white">
						<Code2 className="h-6 w-6 text-red-500" />
						{t("yandex_contest") || "Yandex Contest"}
					</h1>
					<p className="text-slate-400 text-sm">
						{t("yacontest_admin_subtitle") ||
							"Pool of internal Yandex Contest logins handed out to students."}
					</p>
				</div>

				<div className="grid gap-4 sm:grid-cols-3">
					{stats.map((s) => (
						<Card key={s.label} className="border-slate-800 bg-slate-900/50">
							<CardContent className="flex items-center justify-between pt-6">
								<span className="text-slate-400 text-sm">{s.label}</span>
								<span className="font-bold text-2xl text-white">{s.value}</span>
							</CardContent>
						</Card>
					))}
				</div>

				<Card className="border-slate-800 bg-slate-900/50">
					<CardHeader>
						<CardTitle className="text-white">
							{t("yacontest_import_title") || "Import accounts"}
						</CardTitle>
						<CardDescription className="text-slate-400">
							{t("yacontest_import_description") ||
								"Upload the logins/passwords file exported from Yandex Contest, or paste its content (one `login password` pair per line)."}
						</CardDescription>
					</CardHeader>
					<CardContent className="space-y-3 text-slate-300">
						<div className="flex flex-wrap items-center gap-3">
							<input
								type="file"
								accept=".txt,.csv,text/plain"
								onChange={(e) => setImportFile(e.target.files?.[0] ?? null)}
								className="text-slate-300 text-sm file:mr-3 file:rounded-md file:border-slate-700 file:bg-slate-800 file:px-3 file:py-1.5 file:text-slate-200 hover:file:bg-slate-700"
							/>
							{importFile ? (
								<span className="text-slate-400 text-xs">
									{importFile.name}
								</span>
							) : null}
						</div>
						<Textarea
							value={importText}
							onChange={(e) => setImportText(e.target.value)}
							rows={5}
							placeholder={
								t("yacontest_import_paste_placeholder") ||
								"login1 password1\nlogin2 password2"
							}
							className="border-slate-700 bg-slate-800 font-mono text-sm text-white placeholder:text-slate-400"
						/>
						<Button
							className="bg-red-600 text-white hover:bg-red-700"
							onClick={onImportSubmit}
							disabled={importMutation.isPending}
						>
							{importMutation.isPending ? (
								<Loader2 className="mr-2 h-4 w-4 animate-spin" />
							) : (
								<FileUp className="mr-2 h-4 w-4" />
							)}
							{t("yacontest_import_submit") || "Import"}
						</Button>
					</CardContent>
				</Card>

				<Card className="border-slate-800 bg-slate-900/50">
					<CardHeader>
						<CardTitle className="text-white">
							{t("yacontest_accounts_title") || "Accounts"}
						</CardTitle>
					</CardHeader>
					<CardContent className="text-slate-300">
						{query.isError ? (
							<div className="mb-4 text-red-400">
								{(query.error as Error)?.message || "Failed to load accounts"}
							</div>
						) : null}

						<div className="mb-4 flex flex-col gap-3 sm:flex-row">
							<div className="relative flex-1">
								<Search className="-translate-y-1/2 absolute top-1/2 left-3 h-4 w-4 text-slate-500" />
								<Input
									value={searchInput}
									onChange={(e) => setSearchInput(e.target.value)}
									placeholder={
										t("yacontest_search_placeholder") ||
										"Search by login, email or name…"
									}
									className="border-slate-700 bg-slate-800 pl-9 text-white placeholder:text-slate-400"
								/>
							</div>
							<Select
								value={assignedFilter}
								onValueChange={(value) => {
									setAssignedFilter(value as AssignedFilter);
									setOffset(0);
								}}
							>
								<SelectTrigger className="w-[180px] border-slate-700 bg-slate-800 text-white">
									<SelectValue />
								</SelectTrigger>
								<SelectContent className="border-slate-700 bg-slate-800 text-white">
									<SelectItem value="all">
										{t("yacontest_filter_all") || "All"}
									</SelectItem>
									<SelectItem value="assigned">
										{t("yacontest_filter_assigned") || "Assigned"}
									</SelectItem>
									<SelectItem value="free">
										{t("yacontest_filter_free") || "Free"}
									</SelectItem>
								</SelectContent>
							</Select>
						</div>

						{query.isLoading ? (
							<div className="flex items-center gap-2 py-6 text-slate-400 text-sm">
								<Loader2 className="h-4 w-4 animate-spin" />{" "}
								{t("loading") || "Loading..."}
							</div>
						) : accounts.length === 0 ? (
							<div className="py-6 text-slate-400 text-sm">
								{search
									? t("yacontest_no_matches") || "No matching accounts."
									: t("yacontest_no_results") || "No accounts."}
							</div>
						) : (
							<Table>
								<TableHeader>
									<TableRow>
										<TableHead>{t("login") || "Login"}</TableHead>
										<TableHead>{t("password") || "Password"}</TableHead>
										<TableHead>
											{t("yacontest_column_user") || "Assigned user"}
										</TableHead>
										<TableHead>
											{t("yacontest_column_assigned_at") || "Assigned at"}
										</TableHead>
										<TableHead className="text-right">
											{t("yacontest_column_actions") || "Actions"}
										</TableHead>
									</TableRow>
								</TableHeader>
								<TableBody>
									{accounts.map((acc) => (
										<TableRow key={acc.login}>
											<TableCell className="font-medium font-mono text-white">
												{acc.login}
											</TableCell>
											<TableCell>
												<div className="flex items-center gap-2">
													<span className="font-mono text-slate-300">
														{revealed[acc.login] ? acc.password : "••••••••"}
													</span>
													<Button
														variant="outline"
														size="sm"
														className="h-7 w-7 border-slate-700 bg-transparent p-0 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
														title={
															revealed[acc.login]
																? t("yandex_contest_hide_password") ||
																	"Hide password"
																: t("yandex_contest_show_password") ||
																	"Show password"
														}
														onClick={() =>
															setRevealed((prev) => ({
																...prev,
																[acc.login]: !prev[acc.login],
															}))
														}
													>
														{revealed[acc.login] ? (
															<EyeOff className="h-3.5 w-3.5" />
														) : (
															<Eye className="h-3.5 w-3.5" />
														)}
													</Button>
												</div>
											</TableCell>
											<TableCell>
												{acc.user_id ? (
													<div>
														<div className="text-slate-200">
															{acc.user_name}
														</div>
														<div className="text-slate-500 text-xs">
															{acc.user_email}
														</div>
													</div>
												) : (
													<Badge className="bg-emerald-900 text-emerald-200">
														{t("yacontest_filter_free") || "Free"}
													</Badge>
												)}
											</TableCell>
											<TableCell className="text-slate-400">
												{acc.assigned_at
													? new Date(
															parseServerDateMs(acc.assigned_at),
														).toLocaleString()
													: "—"}
											</TableCell>
											<TableCell className="text-right">
												{acc.user_id ? (
													<ConfirmDialog
														title={
															t("yacontest_unassign_title") ||
															"Unassign this account?"
														}
														description={
															t("yacontest_unassign_description") ||
															"The student loses access to these credentials and the login returns to the free pool."
														}
														confirmText={t("yacontest_unassign") || "Unassign"}
														cancelText={t("cancel") || "Cancel"}
														onConfirm={() => unassignMutation.mutate(acc.login)}
													>
														<Button
															variant="outline"
															size="sm"
															className="border-red-900 bg-transparent text-red-300 hover:bg-red-950"
															disabled={unassignMutation.isPending}
														>
															<Unlink className="mr-2 h-4 w-4" />
															{t("yacontest_unassign") || "Unassign"}
														</Button>
													</ConfirmDialog>
												) : (
													<Button
														variant="outline"
														size="sm"
														className="border-slate-700 bg-transparent text-slate-300 hover:bg-slate-800"
														onClick={() => setAssignTarget(acc)}
													>
														<UserPlus className="mr-2 h-4 w-4" />
														{t("yacontest_assign") || "Assign"}
													</Button>
												)}
											</TableCell>
										</TableRow>
									))}
								</TableBody>
							</Table>
						)}

						<div className="mt-4 flex items-center justify-between">
							<div className="text-slate-400 text-sm">
								{t("rating_showing", { from, to, total: matched }) ||
									`Showing ${from}–${to} of ${matched}`}
							</div>
							<div className="flex gap-2">
								<Button
									variant="outline"
									className="border-slate-700 text-white hover:bg-slate-800"
									disabled={!hasPrev || query.isFetching}
									onClick={() => setOffset((o) => Math.max(0, o - PAGE_SIZE))}
								>
									{t("previous") || "Prev"}
								</Button>
								<Button
									variant="outline"
									className="border-slate-700 text-white hover:bg-slate-800"
									disabled={!hasNext || query.isFetching}
									onClick={() => setOffset((o) => o + PAGE_SIZE)}
								>
									{t("next") || "Next"}
								</Button>
							</div>
						</div>
					</CardContent>
				</Card>
			</div>

			<Dialog
				open={assignTarget !== null}
				onOpenChange={(open) => {
					if (!open) closeAssignDialog();
				}}
			>
				<DialogContent className="border-slate-800 bg-slate-900 text-slate-300">
					<DialogHeader>
						<DialogTitle className="text-white">
							{t("yacontest_assign_title") || "Assign to user"}
						</DialogTitle>
						<DialogDescription className="text-slate-400">
							<span className="font-mono text-slate-300">
								{assignTarget?.login}
							</span>{" "}
							—{" "}
							{t("yacontest_assign_description") ||
								"Pick the student who gets these credentials."}
						</DialogDescription>
					</DialogHeader>
					<div className="relative">
						<Search className="-translate-y-1/2 absolute top-1/2 left-3 h-4 w-4 text-slate-500" />
						<Input
							value={userSearchInput}
							onChange={(e) => setUserSearchInput(e.target.value)}
							placeholder={
								t("yacontest_assign_search_placeholder") ||
								"Search users by name or email…"
							}
							className="border-slate-700 bg-slate-800 pl-9 text-white placeholder:text-slate-400"
						/>
					</div>
					<div className="max-h-64 space-y-1 overflow-y-auto">
						{usersQuery.isLoading ? (
							<div className="flex items-center gap-2 py-2 text-slate-400 text-sm">
								<Loader2 className="h-4 w-4 animate-spin" />{" "}
								{t("loading") || "Loading..."}
							</div>
						) : (usersQuery.data?.users ?? []).length === 0 ? (
							<div className="py-2 text-slate-400 text-sm">
								{t("user_no_matches") || "No matching users."}
							</div>
						) : (
							(usersQuery.data?.users ?? []).map((u) => (
								<button
									key={u.id}
									type="button"
									disabled={assignMutation.isPending}
									onClick={() =>
										assignMutation.mutate({
											login: assignTarget?.login ?? "",
											userId: u.id,
										})
									}
									className="flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left hover:bg-slate-800"
								>
									<span className="truncate text-slate-200">{u.username}</span>
									<span className="truncate text-slate-500 text-xs">
										{u.email}
									</span>
								</button>
							))
						)}
					</div>
				</DialogContent>
			</Dialog>

			{authModal ? (
				<AuthModal type={authModal} onClose={() => setAuthModal(null)} />
			) : null}
		</>
	);
}
