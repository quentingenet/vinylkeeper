import { describe, it, expect, vi, afterEach } from "vitest";
import type { ReactNode } from "react";
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { useCollectionLike } from "@hooks/useCollectionLike";
import { queryKeys } from "@utils/queryKeys";

const api = vi.hoisted(() => ({ likeCollection: vi.fn(), unlikeCollection: vi.fn() }));
vi.mock("@services/CollectionApiService", () => ({ collectionApiService: api }));

const KEY = queryKeys.collections.public.list(1, 8, "likes_count");
const list = {
  items: [
    { id: 1, likes_count: 2, is_liked_by_user: false },
    { id: 2, likes_count: 2, is_liked_by_user: false },
  ],
  total: 2,
};

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("useCollectionLike", () => {
  it("changes the count in place, without fetching the list again before its next load", async () => {
    api.likeCollection.mockResolvedValue({});
    api.unlikeCollection.mockResolvedValue({});
    const client = new QueryClient();
    const fetchList = vi.fn().mockResolvedValue(list);
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(
      () => ({ like: useCollectionLike(2), page: useQuery<typeof list>({ queryKey: KEY, queryFn: fetchList, staleTime: 60_000 }) }),
      { wrapper }
    );
    await waitFor(() => expect(result.current.page.data).toBeDefined());

    act(() => result.current.like.like());
    await waitFor(() => expect(result.current.page.data?.items[1]).toEqual({ id: 2, likes_count: 3, is_liked_by_user: true }));
    expect(result.current.page.data?.items[0]).toEqual(list.items[0]);

    act(() => result.current.like.unlike());
    await waitFor(() => expect(result.current.page.data?.items[1].likes_count).toBe(2));

    expect(fetchList).toHaveBeenCalledTimes(1);
    expect(client.getQueryState(KEY)?.isInvalidated).toBe(true);
  });
});
