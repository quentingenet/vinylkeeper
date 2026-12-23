import { BaseApiService } from "./BaseApiService";
import type {
  SpinningNowFilters,
  SpinningNowOptions,
  SpinningNowResult,
  SpinningNowShuffle,
  SpinningNowSource,
} from "@models/ISpinningNow";

export const SPINNING_NOW_PAGE_SIZE = 12;

/** The scope, sent only for the community: without it the API answers on the user's own records. */
function appendSource(params: URLSearchParams, source: SpinningNowSource): void {
  if (source.scope !== "community") return;
  params.append("scope", "community");
  if (source.hideOwned) params.append("hide_owned", "true");
}

/** Repeated keys (moods=a&moods=b), the format the API reads as lists. */
export function buildSpinningNowQuery(
  filters: SpinningNowFilters,
  source: SpinningNowSource,
  limit: number,
  shuffle?: SpinningNowShuffle
): string {
  const params = new URLSearchParams();
  filters.moods.forEach((mood) => params.append("moods", mood));
  filters.eras.forEach((era) => params.append("eras", String(era)));
  filters.genres.forEach((genre) => params.append("genres", genre));
  // The community has no collection to choose from
  if (source.scope === "mine") filters.collections.forEach((id) => params.append("collections", String(id)));
  appendSource(params, source);
  params.append("limit", String(limit));
  if (shuffle) {
    params.append("seed", shuffle.seed);
    params.append("page", String(shuffle.page));
  }
  return params.toString();
}

export class SpinningNowApiService extends BaseApiService {
  async getOptions(source: SpinningNowSource): Promise<SpinningNowOptions> {
    const params = new URLSearchParams();
    appendSource(params, source);
    const query = params.toString();
    return this.get<SpinningNowOptions>(`/spinning-now/options${query ? `?${query}` : ""}`);
  }

  /** A page of a shuffle, or without one a new random draw */
  async pick(
    filters: SpinningNowFilters,
    source: SpinningNowSource,
    limit: number = SPINNING_NOW_PAGE_SIZE,
    shuffle?: SpinningNowShuffle
  ): Promise<SpinningNowResult> {
    return this.get<SpinningNowResult>(`/spinning-now/?${buildSpinningNowQuery(filters, source, limit, shuffle)}`);
  }
}

export const spinningNowApiService = new SpinningNowApiService();
