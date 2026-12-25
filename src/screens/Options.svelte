<script>
  import { onMount } from 'svelte';
  import Shell from '../lib/Shell.svelte';
  import { api } from '../lib/api.js';
  import { keyError, modelError, models, reachError } from '../lib/text.js';

  // S3: manage Gemini and OpenAI API keys, choose the translation model from
  // the supported pool, and choose the language the manga is written in.

  /** Fixed translation behavior, named clearly where a short note helps. */
  const fixed = [
    ['내용 검열', '하지 않음', 'Gemini는 안전 설정을 끄고, 거친 대사나 싸움 장면도 빼지 않고 그대로 옮깁니다.'],
    ['번역 말투 고정', '켬', 'Gemini는 JSON 프리필로, OpenAI는 JSON 스키마로 답의 꼴을 고정합니다.'],
    ['효과음', '번역하지 않음'],
  ];
  const langs = [
    ['ja', '일본어', '일본 원판 만화'],
    ['en', '영어', '영어로 옮긴 만화'],
  ];

  // Track read generation so a late response never overwrites newer state.
  let readGen = 0;
  let loaded = $state(false);
  let failed = $state(false);

  let model = $state(null);
  let modelBusy = $state(false);
  let modelNote = $state('');
  let modelErr = $state(false);

  let geminiTail = $state(undefined);
  let geminiKey = $state('');
  let geminiBusy = $state(null);
  let geminiError = $state('');
  let geminiSaved = $state('');

  let openaiTail = $state(undefined);
  let openaiKey = $state('');
  let openaiBusy = $state(null);
  let openaiError = $state('');
  let openaiSaved = $state('');

  let lang = $state(null);
  let langNote = $state('');

  async function load() {
    const gen = ++readGen;
    failed = false;
    try {
      const s = await api.status();
      if (gen !== readGen) return;
      geminiTail = s.key_set ? s.key_tail : null;
      openaiTail = s.openai_key_set ? s.openai_key_tail : null;
      model = s.model ?? 'gemini-3.1-flash-lite';
      lang = s.source_lang ?? 'ja';
      loaded = true;
    } catch {
      if (gen === readGen) failed = true;
    }
  }

  onMount(load);

  async function chooseModel(option) {
    if (modelBusy) return;
    const before = model;
    model = option.id;
    modelBusy = true;
    modelNote = '';
    modelErr = false;
    try {
      const out = await api.putModel(option.id, option.provider);
      readGen += 1;
      model = out.model;
      modelNote = `바꿨습니다. 새로 여는 페이지부터 ${option.label}로 번역합니다.`;
    } catch (e) {
      model = before;
      modelErr = true;
      modelNote = modelError(e.code);
    } finally {
      modelBusy = false;
    }
  }

  async function chooseLang(value) {
    const before = lang;
    lang = value;
    langNote = '';
    try {
      await api.putSourceLang(value);
      readGen += 1;
      langNote = '바꿨습니다. 새로 여는 페이지부터 이 언어로 읽습니다.';
    } catch {
      lang = before;
      langNote = `바꾸지 못했습니다. ${reachError()}`;
    }
  }

  async function putGemini(value, what) {
    geminiBusy = what;
    geminiError = '';
    geminiSaved = '';
    try {
      const out = await api.putKey(value);
      readGen += 1;
      geminiTail = out.key_set ? out.key_tail : null;
      geminiKey = '';
      geminiSaved = out.key_set ? '키를 저장했습니다. 이제 만화 페이지를 열면 번역합니다.' : '키를 지웠습니다.';
    } catch (e) {
      // What was typed stays, to be checked and fixed.
      geminiError = keyError(e.code);
    } finally {
      geminiBusy = null;
    }
  }

  async function putOpenAi(value, what) {
    openaiBusy = what;
    openaiError = '';
    openaiSaved = '';
    try {
      const out = await api.putOpenAiKey(value);
      readGen += 1;
      openaiTail = out.key_set ? out.key_tail : null;
      openaiKey = '';
      openaiSaved = out.key_set ? '키를 저장했습니다. 이제 GPT-6 Luna로 번역할 수 있습니다.' : '키를 지웠습니다.';
    } catch (e) {
      openaiError = keyError(e.code);
    } finally {
      openaiBusy = null;
    }
  }

  // Inputs and save buttons wait for the first read and for a save under way.
  // A failed read leaves them open so a new key can still be entered.
  let geminiLocked = $derived(!!geminiBusy || (geminiTail === undefined && !failed));
  let openaiLocked = $derived(!!openaiBusy || (openaiTail === undefined && !failed));
  let selectedModel = $derived(models.find((m) => m.id === model) ?? null);
  let selectedProviderMissingKey = $derived(
    loaded && selectedModel
      ? selectedModel.provider === 'openai'
        ? openaiTail === null
        : geminiTail === null
      : false,
  );

  const saveGemini = (event) => {
    event.preventDefault();
    if (geminiKey.trim()) putGemini(geminiKey.trim(), 'save');
    else geminiError = '넣을 키를 먼저 붙여 넣어 주세요.';
  };

  const saveOpenAi = (event) => {
    event.preventDefault();
    if (openaiKey.trim()) putOpenAi(openaiKey.trim(), 'save');
    else openaiError = '넣을 키를 먼저 붙여 넣어 주세요.';
  };
</script>

<Shell title="설정" current="/options">
  <div class="grid max-w-[72rem] items-start gap-4 min-[62rem]:grid-cols-2 min-[62rem]:gap-6">
    <section data-feature="set-model" aria-busy={model === null && !failed} class="min-w-0 rounded-xl border border-gray-300 bg-white p-4 min-[62rem]:p-6">
      <fieldset class="m-0 border-0 p-0" disabled={model === null || modelBusy}>
        <legend class="p-0 text-xl leading-[1.3] font-bold">번역 모델</legend>
        <p class="m-0 mt-2 text-sm text-muted">번역에 쓸 모델을 고릅니다. 각 제공자의 API 키가 필요합니다.</p>
        <div class="mt-4 flex flex-col gap-2">
          {#each models as option (option.id)}
            <label
              class={[
                'flex min-h-12 cursor-pointer items-center gap-3 rounded-lg border px-4 py-2',
                model === option.id ? 'border-primary bg-selection' : 'border-gray-300',
              ]}
            >
              <input
                type="radio"
                name="translation-model"
                value={option.id}
                checked={model === option.id}
                onchange={() => chooseModel(option)}
                class="size-5 shrink-0"
              />
              <span class="flex min-w-0 flex-col">
                <span class="flex flex-wrap items-baseline gap-x-2">
                  <span class="font-semibold">{option.label}</span>
                  <span class="font-mono text-sm text-muted">{option.id}</span>
                </span>
                <span class="text-sm text-muted">{option.note}</span>
              </span>
            </label>
          {/each}
        </div>
      </fieldset>
      {#if selectedProviderMissingKey}
        <p class="m-0 mt-3 rounded-lg bg-gray-200 px-4 py-2 text-sm">
          {selectedModel?.provider === 'openai' ? 'OpenAI API 키' : 'Gemini API 키'}가 아직 없습니다. 아래에서 먼저 저장해 주세요.
        </p>
      {/if}
      <p role="status" class={['m-0 mt-2 text-sm', modelErr ? 'text-red-700' : 'text-muted']}>{modelNote}</p>
    </section>

    <section data-feature="set-source-lang" class="min-w-0 rounded-xl border border-gray-300 bg-white p-4 min-[62rem]:p-6">
      <fieldset class="m-0 border-0 p-0" disabled={lang === null}>
        <legend class="p-0 text-xl leading-[1.3] font-bold">원문 언어</legend>
        <p class="m-0 mt-2 text-sm text-muted">읽는 만화가 어느 말로 쓰였는지 고릅니다. 한국어로 옮깁니다.</p>
        <div class="mt-4 flex flex-col gap-2">
          {#each langs as [value, name, note] (value)}
            <label class={['flex min-h-12 cursor-pointer items-center gap-3 rounded-lg border px-4', lang === value ? 'border-primary bg-selection' : 'border-gray-300']}>
              <input type="radio" name="source-lang" {value} checked={lang === value} onchange={() => chooseLang(value)} class="size-5 shrink-0" />
              <span class="font-semibold">{name}</span>
              <span class="text-sm text-muted">{note}</span>
            </label>
          {/each}
        </div>
      </fieldset>
      <p role="status" class="m-0 mt-2 text-sm text-muted">{langNote}</p>
    </section>

    <section data-feature="set-gemini-key" aria-busy={geminiTail === undefined && !failed} class="min-w-0 rounded-xl border border-gray-300 bg-white p-4 min-[62rem]:p-6">
      <h2 class="m-0 text-xl leading-[1.3] font-bold">Gemini API 키</h2>
      <div class="mt-2 flex items-center justify-between gap-2">
        <span>저장된 키 (끝 네 글자)</span>
        {#if failed && geminiTail === undefined}
          <span class="text-muted">알 수 없음</span>
        {:else if geminiTail === undefined}
          <span class="inline-block h-4 w-18 rounded bg-gray-300" aria-hidden="true"></span>
        {:else if geminiTail}
          <span class="font-mono">••••{geminiTail}</span>
        {:else}
          <span class="text-muted">없음</span>
        {/if}
      </div>

      {#if failed}
        <div role="alert" class="mt-4 rounded-lg bg-red-50 px-4 py-2 text-sm">
          <p class="m-0">저장된 키를 읽지 못했습니다. {reachError()}</p>
          <button type="button" onclick={load} class="mt-2 min-h-12 rounded-lg border border-control bg-white px-4">다시 읽기</button>
        </div>
      {:else if geminiTail === null}
        <p class="m-0 mt-4 rounded-lg bg-gray-200 px-4 py-2 text-sm">저장된 키가 없습니다. 키를 넣어야 번역할 수 있습니다.</p>
      {/if}

      <form onsubmit={saveGemini}>
        <label for="gemini-key-input" class="mt-4 block text-sm text-muted">
          {geminiTail ? '바꿀 새 키' : '새 키'}
        </label>
        <input
          id="gemini-key-input"
          type="text"
          data-feature="set-gemini-key"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          placeholder="AIza... 또는 AQ.... 키"
          bind:value={geminiKey}
          disabled={geminiLocked}
          aria-invalid={!!geminiError}
          aria-describedby="gemini-key-help"
          class={[
            'mt-1 box-border block min-h-12 w-full rounded-lg border bg-surface px-4 py-2 text-base text-ink disabled:bg-gray-100 disabled:opacity-60',
            geminiError ? 'border-red-600' : 'border-control',
          ]}
        />
        <p id="gemini-key-help" class={['m-0 mt-1 text-sm', geminiError ? 'text-red-700' : 'text-muted']}>
          {geminiError || geminiSaved || 'Google AI Studio(AIza...) 또는 Vertex AI Express(AQ.) 키를 넣습니다. AQ. 키는 자동으로 Vertex AI Express로 연결됩니다.'}
        </p>
        <div class="mt-4 flex flex-wrap gap-2">
          <button
            type="submit"
            data-feature="set-gemini-key"
            disabled={geminiLocked}
            class="min-h-12 flex-[2_1_160px] rounded-lg bg-primary font-semibold text-white disabled:bg-gray-400"
          >
            {geminiBusy === 'save' ? '저장하는 중' : '저장'}
          </button>
          <button
            type="button"
            data-feature="set-gemini-key"
            disabled={!!geminiBusy || !geminiTail}
            onclick={() => putGemini('', 'delete')}
            class="min-h-12 flex-[1_1_120px] rounded-lg border border-control bg-gray-200 text-ink disabled:text-gray-400"
          >
            {geminiBusy === 'delete' ? '지우는 중' : '키 지우기'}
          </button>
        </div>
      </form>
      <p class="m-0 mt-4 rounded-lg bg-gray-200 px-4 py-2 text-sm">키는 이 기기에만 암호화해 저장하고, 번역 요청 말고는 기기 밖으로 나가지 않습니다.</p>
    </section>

    <section data-feature="set-openai-key" aria-busy={openaiTail === undefined && !failed} class="min-w-0 rounded-xl border border-gray-300 bg-white p-4 min-[62rem]:p-6">
      <h2 class="m-0 text-xl leading-[1.3] font-bold">OpenAI API 키</h2>
      <div class="mt-2 flex items-center justify-between gap-2">
        <span>저장된 키 (끝 네 글자)</span>
        {#if failed && openaiTail === undefined}
          <span class="text-muted">알 수 없음</span>
        {:else if openaiTail === undefined}
          <span class="inline-block h-4 w-18 rounded bg-gray-300" aria-hidden="true"></span>
        {:else if openaiTail}
          <span class="font-mono">••••{openaiTail}</span>
        {:else}
          <span class="text-muted">없음</span>
        {/if}
      </div>

      {#if openaiTail === null}
        <p class="m-0 mt-4 rounded-lg bg-gray-200 px-4 py-2 text-sm">저장된 OpenAI 키가 없습니다. GPT-6 Luna를 쓰려면 키를 넣어 주세요.</p>
      {/if}

      <form onsubmit={saveOpenAi}>
        <label for="openai-key-input" class="mt-4 block text-sm text-muted">
          {openaiTail ? '바꿀 새 OpenAI 키' : '새 OpenAI 키'}
        </label>
        <input
          id="openai-key-input"
          type="text"
          data-feature="set-openai-key"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          placeholder="sk-... 또는 sk-proj-... 키"
          bind:value={openaiKey}
          disabled={openaiLocked}
          aria-invalid={!!openaiError}
          aria-describedby="openai-key-help"
          class={[
            'mt-1 box-border block min-h-12 w-full rounded-lg border bg-surface px-4 py-2 text-base text-ink disabled:bg-gray-100 disabled:opacity-60',
            openaiError ? 'border-red-600' : 'border-control',
          ]}
        />
        <p id="openai-key-help" class={['m-0 mt-1 text-sm', openaiError ? 'text-red-700' : 'text-muted']}>
          {openaiError || openaiSaved || 'OpenAI에서 발급받은 sk-... 또는 sk-proj-... 키를 넣습니다.'}
        </p>
        <div class="mt-4 flex flex-wrap gap-2">
          <button
            type="submit"
            data-feature="set-openai-key"
            disabled={openaiLocked}
            class="min-h-12 flex-[2_1_160px] rounded-lg bg-primary font-semibold text-white disabled:bg-gray-400"
          >
            {openaiBusy === 'save' ? '저장하는 중' : 'OpenAI 저장'}
          </button>
          <button
            type="button"
            data-feature="set-openai-key"
            disabled={!!openaiBusy || !openaiTail}
            onclick={() => putOpenAi('', 'delete')}
            class="min-h-12 flex-[1_1_136px] whitespace-nowrap rounded-lg border border-control bg-gray-200 px-3 text-ink disabled:text-gray-400"
          >
            {openaiBusy === 'delete' ? '지우는 중' : 'OpenAI 키 지우기'}
          </button>
        </div>
      </form>
      <p class="m-0 mt-4 rounded-lg bg-gray-200 px-4 py-2 text-sm">OpenAI 키도 이 기기에만 따로 암호화해 저장합니다.</p>
    </section>

    <section class="min-w-0 rounded-xl border border-gray-300 bg-white p-4 min-[62rem]:col-span-2 min-[62rem]:p-6">
      <h2 class="m-0 text-xl leading-[1.3] font-bold">번역 방식</h2>
      <dl class="m-0 mt-4 flex flex-col gap-2">
        {#each fixed as [name, value, note] (name)}
          <div class="flex flex-wrap items-center justify-between gap-x-2">
            <dt>{name}</dt>
            <dd class="m-0 text-muted">{value}</dd>
            {#if note}<p class="m-0 w-full text-sm text-muted">{note}</p>{/if}
          </div>
        {/each}
      </dl>
      <p class="m-0 mt-4 text-sm text-muted">이 항목은 고정이라 바꿀 수 없습니다.</p>
    </section>
  </div>
</Shell>
