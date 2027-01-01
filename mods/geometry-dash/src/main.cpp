// Tells HeartDeck on the same computer how far the player gets in a level. HeartDeck writes its
// address into a small file, see geometry_dash.rs. Nothing in the game is changed.

#include <chrono>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include <Geode/Geode.hpp>
#include <Geode/modify/PlayLayer.hpp>
#include <Geode/utils/async.hpp>
#include <Geode/utils/web.hpp>

using namespace geode::prelude;
using Clock = std::chrono::steady_clock;

namespace {

constexpr auto MOVE_EVERY = std::chrono::seconds(1);
// HeartDeck may be closed, and then there is no reason to call it all the time.
constexpr auto CALL_AGAIN = std::chrono::seconds(10);
constexpr size_t MOST_WAITING = 100;

struct Link {
    int port;
    std::string key;
};

std::optional<std::filesystem::path> linkFile() {
#ifdef GEODE_IS_WINDOWS
    // The wide version, because names of users are not always Latin.
    auto folder = _wgetenv(L"APPDATA");
    if (!folder) return std::nullopt;
    auto settings = std::filesystem::path(folder);
#else
    auto folder = std::getenv("HOME");
    if (!folder) return std::nullopt;
    auto settings = std::filesystem::path(folder) / "Library" / "Application Support";
#endif
    return settings / "io.github.soulsb.heartdeck" / "geometry-dash.json";
}

std::optional<Link> readLink() {
    auto path = linkFile();
    if (!path) return std::nullopt;
    std::ifstream file(*path, std::ios::binary);
    if (!file) return std::nullopt;
    std::string text{std::istreambuf_iterator<char>(file), std::istreambuf_iterator<char>()};
    auto json = matjson::parse(text);
    if (!json) return std::nullopt;
    auto value = json.unwrap();
    auto port = value["port"].asInt();
    auto key = value["key"].asString();
    if (!port || !key) return std::nullopt;
    return Link{static_cast<int>(port.unwrap()), key.unwrap()};
}

// Everything here happens on the main thread. One request at a time keeps the events in order.
class Sender {
public:
    static Sender& get() {
        static Sender sender;
        return sender;
    }

    // The address may have changed since the last level.
    void refresh() { m_link.reset(); }

    void add(matjson::Value event) {
        if (Clock::now() < m_quietUntil) return;
        if (m_waiting.size() < MOST_WAITING) m_waiting.push_back(std::move(event));
        flush();
    }

private:
    std::optional<Link> m_link;
    std::vector<matjson::Value> m_waiting;
    Clock::time_point m_quietUntil{};
    bool m_busy = false;

    void giveUp() {
        m_link.reset();
        m_waiting.clear();
        m_quietUntil = Clock::now() + CALL_AGAIN;
    }

    void flush() {
        if (m_busy || m_waiting.empty()) return;
        if (!m_link) m_link = readLink();
        if (!m_link) return giveUp();

        auto body = matjson::makeObject({
            {"geometry_dash", matjson::makeObject({
                {"key", m_link->key},
                {"events", std::exchange(m_waiting, {})},
            })},
        });
        web::WebRequest request;
#if GEODE_COMP_GD_VERSION >= 22090
        request.timeout(asp::Duration::fromSecs(3));
#else
        request.timeout(std::chrono::seconds(3));
#endif
        request.bodyJSON(body);
        m_busy = true;
        async::spawn(
            request.post(fmt::format("http://127.0.0.1:{}/geometry-dash", m_link->port)),
            [this](web::WebResponse response) {
                m_busy = false;
                if (response.ok()) flush();
                else giveUp();
            }
        );
    }
};

}

class $modify(HeartDeckPlayLayer, PlayLayer) {
    struct Fields {
        // The game can call the same death twice, once for each player.
        bool m_over = true;
        Clock::time_point m_told{};
    };

    // Practice and start positions say nothing about the level as a whole.
    bool whole() { return !m_isPracticeMode && !m_isTestMode; }

    void tell(char const* what, std::optional<double> percent) {
        m_fields->m_told = Clock::now();
        Sender::get().add(matjson::makeObject({
            {"event", what},
            {"id", static_cast<int>(m_level->m_levelID.value())},
            {"name", std::string(m_level->m_levelName)},
            {"attempt", whole() ? m_attempts : 0},
            {"percent", percent && !m_level->isPlatformer() ? matjson::Value(*percent) : matjson::Value(nullptr)},
        }));
    }

#if GEODE_COMP_GD_VERSION >= 22090
    bool init(GJGameLevel* level, bool dontCreateObjects) {
        Sender::get().refresh();
        return PlayLayer::init(level, dontCreateObjects);
    }
#else
    bool init(GJGameLevel* level, bool useReplay, bool dontCreateObjects) {
        Sender::get().refresh();
        return PlayLayer::init(level, useReplay, dontCreateObjects);
    }
#endif

    void resetLevel() {
        PlayLayer::resetLevel();
        m_fields->m_over = false;
        tell("start", getCurrentPercent());
    }

    void postUpdate(float dt) {
        PlayLayer::postUpdate(dt);
        if (m_fields->m_over || Clock::now() - m_fields->m_told < MOVE_EVERY) return;
        tell("move", getCurrentPercent());
    }

    void destroyPlayer(PlayerObject* player, GameObject* object) {
        PlayLayer::destroyPlayer(player, object);
        // The game also calls this at the start of every attempt, to catch cheats, and the player lives on.
        if (m_fields->m_over || !player || !player->m_isDead) return;
        m_fields->m_over = true;
        tell("death", getCurrentPercent());
    }

    void levelComplete() {
        PlayLayer::levelComplete();
        if (m_fields->m_over) return;
        m_fields->m_over = true;
        if (whole()) tell("complete", 100.0);
    }
};
