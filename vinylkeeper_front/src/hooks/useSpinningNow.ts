import { useCallback, useMemo, useState } from "react";
import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import { SPINNING_NOW_PAGE_SIZE, spinningNowApiService } from "@services/SpinningNowApiService";
import { useLastPageWhenEmpty } from "@hooks/useLastPageWhenEmpty";
import { queryKeys } from "@utils/queryKeys";
import type {
  SpinningNowAlbum,
  SpinningNowFilters,
  SpinningNowOptions,
  SpinningNowScope,
  SpinningNowSource,
} from "@models/ISpinningNow";

const NO_FILTERS: SpinningNowFilters = { moods: [], eras: [], genres: [], collections: [] };

function toggle<T>(values: T[], value: T): T[] {
  return values.includes(value) ? values.filter((v) => v !== value) : [...values, value];
}

/** 16 hex characters: the API takes 1 to 32 letters or digits */
export function newShuffleSeed(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(8)), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/**
 * The filters the options of the scope offer. A value they do not offer (chosen in the other
 * scope) would be a chip nobody can see nor unselect: it is not applied, and comes back with
 * its scope. The community has no collection to choose from.
 */
export function applicableFilters(
  filters: SpinningNowFilters,
  options: SpinningNowOptions | undefined,
  scope: SpinningNowScope
): SpinningNowFilters {
  if (!options) return filters;
  const moods = new Set(options.moods.map((m) => m.name));
  const eras = new Set(options.eras.map((e) => e.decade));
  const genres = new Set(options.genres.map((g) => g.name));
  const collections = new Set(options.collections.map((c) => c.id));
  return {
    moods: filters.moods.filter((mood) => moods.has(mood)),
    eras: filters.eras.filter((era) => eras.has(era)),
    genres: filters.genres.filter((genre) => genres.has(genre)),
    collections: scope === "mine" ? filters.collections.filter((id) => collections.has(id)) : [],
  };
}

/**
 * Filters, shuffled pages and "Surprise me" for the Spinning now page. Opened with filters (from
 * the Dashboard stats, which are the user's own) it starts on the user's records, otherwise on the
 * community.
 */
export function useSpinningNow(initialFilters?: Partial<SpinningNowFilters>) {
  const [filters, setFilters] = useState<SpinningNowFilters>(() => ({ ...NO_FILTERS, ...initialFilters }));
  const [source, setSource] = useState<SpinningNowSource>(() => ({
    scope: initialFilters ? "mine" : "community",
    hideOwned: false,
  }));
  const [seed, setSeed] = useState(newShuffleSeed);
  const [page, setPage] = useState(1);

  const optionsQuery = useQuery({
    queryKey: queryKeys.spinningNow.options(source),
    // With the scope they belong to: while the other scope loads, the page still shows these
    queryFn: async () => ({ source, options: await spinningNowApiService.getOptions(source) }),
    // Switching scope keeps the page on screen while the new counts load
    placeholderData: keepPreviousData,
  });
  const options = optionsQuery.data?.options;
  const optionsAreCurrent = !!options && !optionsQuery.isPlaceholderData;
  // The source of what is on screen: the page fades to the new one once its options are there
  const shownSource = optionsQuery.data?.source ?? source;

  const applied = useMemo(() => applicableFilters(filters, options, source.scope), [filters, options, source.scope]);
  const hasAlbums = (options?.total_albums ?? 0) > 0;

  const resultsQuery = useQuery({
    queryKey: queryKeys.spinningNow.pick(applied, source, { seed, page }),
    queryFn: () => spinningNowApiService.pick(applied, source, SPINNING_NOW_PAGE_SIZE, { seed, page }),
    // Only once the options of the scope are known: the filters applied depend on them
    enabled: hasAlbums && optionsAreCurrent,
    // The current page stays on screen while the next one loads
    placeholderData: keepPreviousData,
  });

  const results = resultsQuery.data;
  const totalPages = Math.max(1, Math.ceil((results?.total ?? 0) / SPINNING_NOW_PAGE_SIZE));
  // Records removed meanwhile can leave the last page empty: show the last one that still exists
  useLastPageWhenEmpty(
    page,
    setPage,
    results && !resultsQuery.isPlaceholderData ? results.items.length : undefined,
    totalPages
  );

  const surprise = useMutation({
    mutationFn: async (): Promise<SpinningNowAlbum | null> =>
      (await spinningNowApiService.pick(applied, source, 1)).items[0] ?? null,
  });

  // Any change of what is asked starts again from the first page of the shuffle
  const changeFilters = useCallback((next: SpinningNowFilters) => {
    setFilters(next);
    setPage(1);
  }, []);
  const toggleMood = (mood: string) => changeFilters({ ...applied, moods: toggle(applied.moods, mood) });
  const toggleEra = (era: number) => changeFilters({ ...applied, eras: toggle(applied.eras, era) });
  const toggleGenre = (genre: string) => changeFilters({ ...applied, genres: toggle(applied.genres, genre) });
  const toggleCollection = (id: number) =>
    changeFilters({ ...applied, collections: toggle(applied.collections, id) });
  const clearFilters = () => changeFilters(NO_FILTERS);

  const changeScope = useCallback((scope: SpinningNowScope) => {
    setSource((current) => ({ ...current, scope }));
    setPage(1);
  }, []);
  const changeHideOwned = useCallback((hideOwned: boolean) => {
    setSource((current) => ({ ...current, hideOwned }));
    setPage(1);
  }, []);
  const shuffle = useCallback(() => {
    setSeed(newShuffleSeed());
    setPage(1);
  }, []);

  const hasFilters =
    applied.moods.length + applied.eras.length + applied.genres.length + applied.collections.length > 0;

  return {
    filters: applied,
    source,
    options,
    shownSource,
    hasFilters,
    hasAlbums,
    optionsQuery,
    resultsQuery,
    page,
    totalPages,
    setPage,
    surprise,
    shuffle,
    changeScope,
    changeHideOwned,
    toggleMood,
    toggleEra,
    toggleGenre,
    toggleCollection,
    clearFilters,
  };
}
