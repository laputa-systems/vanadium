#pragma once

#include <LibFetch/Fetch/Engine/KnownHSTSHostProvider.h>

class LoopbackHSTS final : public Web::Fetch::Engine::KnownHSTSHostProvider {
public:
    explicit LoopbackHSTS(Web::Fetch::Engine::KnownHSTSHostProvider& provider)
        : m_provider(provider)
    {
    }

    Optional<bool> known_answer(String const& host) const override;

    void look_up(Web::Fetch::Infrastructure::FetchParams const& params, String const& host, Function<void(bool)> reply) override
    {
        m_provider->look_up(params, host, move(reply));
    }

private:
    NonnullRefPtr<Web::Fetch::Engine::KnownHSTSHostProvider> m_provider;
};
